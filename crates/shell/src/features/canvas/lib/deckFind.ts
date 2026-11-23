/**
 * Find inside a reader or an extracted page: where the query lies in each page's text, as
 * marks over the picture, and then in its notes, page by page.
 */

import { parseMarkdown, type Block } from '@/features/ai/lib/markdown'
import type { CardDeck, DeckSlide, SlideLine } from '@/features/canvas/lib/cardDeck'
import { spansText } from '@/features/canvas/lib/canvasFind'
import { markOf, type SlideMark } from '@/features/canvas/lib/deckMarks'
import { joint } from '@/features/canvas/lib/deckQuote'
import { MAX_FOUND } from '@/features/canvas/lib/tableFind'
import { foldQuery, foldText, pieceAt, placesIn, type Folded } from '@/features/canvas/lib/textFind'

/** A match in a page's text, or the `note`th in its notes. */
export type PageAt = { slide: number; mark: SlideMark } | { slide: number; note: number }

export interface ReaderFinds {
  found: PageAt[]
  more: boolean
}

/** What a reader or an extracted page shows of a find inside it. */
export interface PageFinds {
  found: readonly PageAt[]
  current: PageAt | null
  /** The query folded. */
  query: string
  /** Counts each go to a match. */
  seq: number
}

/** A page's lines joined as they read, and where each line starts in that text. */
interface PageText {
  folded: Folded
  starts: number[]
}

export interface PageCache {
  pages: WeakMap<readonly SlideLine[], PageText>
  notes: WeakMap<DeckSlide, Folded[]>
}

export const pageCache = (): PageCache => ({ pages: new WeakMap(), notes: new WeakMap() })

const NO_NOTES: readonly Folded[] = []

function partsOf(block: Block): string[] {
  switch (block.kind) {
    case 'paragraph':
    case 'heading':
      return [spansText(block.spans)]
    case 'code':
      return [block.text]
    case 'list':
      return block.items.map((item) => spansText(item.spans))
    case 'quote':
      return block.lines.map(spansText)
    case 'table':
      return [...block.header, ...block.rows.flat()].map(spansText)
    case 'rule':
      return []
  }
}

/** The notes' text as it shows, a part per block, list item, quote line and table cell; no match spans two. */
export const notesParts = (notes: string): string[] => parseMarkdown(notes).flatMap(partsOf)

function pageText(lines: readonly SlideLine[], ratio: number): PageText {
  let text = ''
  const starts: number[] = []
  lines.forEach((line, i) => {
    if (i > 0) text += joint(lines[i - 1], line, ratio, lines[i - 1][4], line[4])
    starts.push(text.length)
    text += line[4]
  })
  return { folded: foldText(text), starts }
}

function textOf(lines: readonly SlideLine[] | undefined, ratio: number, cache: PageCache): PageText | null {
  if (!lines || lines.length === 0) return null
  let text = cache.pages.get(lines)
  if (!text) {
    text = pageText(lines, ratio)
    cache.pages.set(lines, text)
  }
  return text
}

function notesOf(slide: DeckSlide, cache: PageCache): readonly Folded[] {
  if (!slide.notes) return NO_NOTES
  let parts = cache.notes.get(slide)
  if (!parts) {
    parts = notesParts(slide.notes).map(foldText)
    cache.notes.set(slide, parts)
  }
  return parts
}

/** A match in the joined text as a mark over the lines; one starting or ending in a joint keeps to the text. */
function markAt(lines: readonly SlideLine[], starts: readonly number[], place: [number, number]): SlideMark | null {
  const [start, end] = place
  const first = pieceAt(starts, start)
  const last = pieceAt(starts, end - 1)
  return markOf(lines, { line: first, offset: start - starts[first] }, { line: last, offset: end - starts[last] })
}

function add(
  found: PageAt[],
  slide: number,
  q: string,
  page: PageText | null,
  lines: readonly SlideLine[],
  notes: readonly Folded[],
): boolean {
  const room = () => MAX_FOUND + 1 - found.length
  if (page) {
    for (const place of placesIn(page.folded, q, room())) {
      const mark = markAt(lines, page.starts, place)
      if (mark) found.push({ slide, mark })
    }
  }
  let note = 0
  for (const part of notes) {
    const places = placesIn(part, q, room()).length
    for (let i = 0; i < places; i++) found.push({ slide, note: note++ })
  }
  if (found.length <= MAX_FOUND) return true
  found.splice(MAX_FOUND)
  return false
}

export function findInDeck(deck: CardDeck, query: string, cache: PageCache): ReaderFinds {
  const q = foldQuery(query)
  const found: PageAt[] = []
  if (q === '') return { found, more: false }
  for (let at = 0; at < deck.slides.length; at++) {
    const slide = deck.slides[at]
    const page = textOf(slide.lines, slide.image.w / slide.image.h, cache)
    if (!add(found, at, q, page, slide.lines ?? [], notesOf(slide, cache))) return { found, more: true }
  }
  return { found, more: false }
}

/** An extracted page's matches, as its only page. */
export function findInLines(lines: readonly SlideLine[], ratio: number, query: string, cache: PageCache): ReaderFinds {
  const q = foldQuery(query)
  const found: PageAt[] = []
  if (q === '') return { found, more: false }
  const more = !add(found, 0, q, textOf(lines, ratio, cache), lines, NO_NOTES)
  return { found, more }
}

/** The first match on the page shown or after it, else the first. */
export function pageStart(found: readonly PageAt[], shown: number): number {
  const at = found.findIndex((f) => f.slide >= shown)
  return at < 0 ? 0 : at
}
