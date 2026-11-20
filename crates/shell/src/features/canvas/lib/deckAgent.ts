/**
 * A deck card as the canvas agent sees it: its slides' text, highlights and notes, read
 * in parts, and notes the agent writes into them. The slides stay as they are.
 */

import { fail, finite, records } from '@/features/canvas/lib/agentTool'
import type { CanvasCard, CanvasDoc } from '@/features/canvas/lib/canvas'
import {
  capNotes,
  flipDeck,
  MAX_NOTES,
  setSlideNotes,
  shownSlide,
  type CardDeck,
  type DeckSlide,
} from '@/features/canvas/lib/canvasDeck'
import type { ToolOutcome } from '@/features/canvas/lib/canvasAgent'
import { addQuote, quoteOf } from '@/features/canvas/lib/deckQuote'

/** How much slide text and notes one read hands back, across every deck in it. */
const READ_CHARS = 30_000
const MAX_EDITS = 120
const QUOTE_SHOWN = 80
/** A selected deck's shown slide in the request: its text, then its notes. */
const CONTEXT_TEXT = 2_000
const CONTEXT_NOTES = 1_500
const CONTEXT_MARKS = 1_000

/** What is left of a read's characters. */
export interface Room {
  left: number
}

export const readRoom = (): Room => ({ left: READ_CHARS })

interface SlideRead {
  slide: number
  text: string
  highlights?: string[]
  notes?: string
}

/** A slide's text in reading order, a row a line. */
export function slideText(slide: DeckSlide): string {
  const lines = slide.lines ?? []
  if (lines.length === 0) return ''
  const last = lines.length - 1
  const end = { line: last, offset: lines[last][4].length }
  return quoteOf(lines, slide.image.w / slide.image.h, { line: 0, offset: 0 }, end)?.text ?? ''
}

/** The text of each highlight on a slide, in reading order. */
export function slideHighlights(slide: DeckSlide): string[] {
  const lines = slide.lines ?? []
  const ratio = slide.image.w / slide.image.h
  return (slide.marks ?? []).flatMap(([line, offset, last, end]) => {
    const text = quoteOf(lines, ratio, { line, offset }, { line: last, offset: end })?.text
    return text ? [text] : []
  })
}

const deckOf = (card: CanvasCard): CardDeck => card.deck ?? fail(`card ${card.id} is not a deck`)
const named = (card: CanvasCard) => card.text || 'Untitled'

/**
 * Slides `from` to `to`, counted from 1, as many as `room` holds; `next_slide` is where a cut
 * stopped. `oneAtLeast` takes the first slide whatever its size.
 */
function slidesOf(deck: CardDeck, from: number, to: number, room: Room, oneAtLeast: boolean) {
  const slides: SlideRead[] = []
  for (let n = from; n <= to; n++) {
    const slide = deck.slides[n - 1]
    const text = slideText(slide)
    const highlights = slideHighlights(slide)
    const size = text.length + highlights.join('').length + (slide.notes?.length ?? 0)
    if (size > room.left && (slides.length > 0 || !oneAtLeast)) return { slides, next_slide: n }
    room.left = Math.max(0, room.left - size)
    slides.push({
      slide: n,
      text,
      ...(highlights.length > 0 ? { highlights } : {}),
      ...(slide.notes ? { notes: slide.notes } : {}),
    })
  }
  return { slides }
}

/** What read_cards gives for a deck, from the room the whole read shares. */
export function deckRead(card: CanvasCard, room: Room) {
  const deck = deckOf(card)
  return {
    id: card.id,
    kind: 'deck',
    text: card.text,
    slide_count: deck.slides.length,
    shown: shownSlide(deck) + 1,
    ...(deck.total ? { file_pages: deck.total } : {}),
    ...slidesOf(deck, 1, deck.slides.length, room, false),
  }
}

const deckCard = (doc: CanvasDoc, id: unknown): CanvasCard => {
  const card = typeof id === 'string' ? doc.cards.find((c) => c.id === id) : undefined
  if (!card) return fail(`there is no card ${String(id)}`)
  deckOf(card)
  return card
}

const slideNumber = (n: unknown, count: number, fallback: number) =>
  finite(n) ? Math.min(count, Math.max(1, Math.round(n))) : fallback

export function readSlides(doc: CanvasDoc, args: Record<string, unknown>): ToolOutcome {
  const card = deckCard(doc, args.id)
  const deck = deckOf(card)
  const count = deck.slides.length
  const from = slideNumber(args.from, count, 1)
  const to = Math.max(from, slideNumber(args.to, count, count))
  const read = slidesOf(deck, from, to, readRoom(), true)
  const last = read.slides[read.slides.length - 1].slide
  const which = last === from ? `slide ${from}` : `slides ${from} to ${last}`
  return {
    doc,
    result: JSON.stringify({ id: card.id, slide_count: count, ...read }),
    summary: `Read ${which} of “${named(card)}”`,
    details: [],
  }
}

const tidy = (text: string) => text.normalize('NFC').replace(/\s+/g, ' ').trim()
const bare = (quote: string) =>
  quote
    .split('\n')
    .map((line) => line.replace(/^\s*>\s?/, ''))
    .join('\n')

function addNote(notes: string, more: string): string {
  const added = more.trim()
  if (added === '') return notes
  return notes.trim() === '' ? added : `${notes.trimEnd()}\n\n${added}`
}

/** The notes one entry leaves, or why it writes nothing. */
function edited(entry: Record<string, unknown>, slide: DeckSlide): string | { problem: string } {
  const n = entry.slide as number
  const { notes, quote, add } = entry
  if (typeof notes !== 'string' && typeof quote !== 'string' && typeof add !== 'string')
    return { problem: `slide ${n}: give notes, quote or add` }
  const said = tidy(slideText(slide))
  const raw = typeof quote === 'string' ? quote : ''
  const words = [raw, bare(raw)].find((q) => tidy(q) !== '' && said.includes(tidy(q)))
  if (typeof quote === 'string' && words === undefined)
    return {
      problem: `slide ${n} does not say “${tidy(quote).slice(0, QUOTE_SHOWN)}”; quote its text exactly, or use add`,
    }
  let text = typeof notes === 'string' ? notes : (slide.notes ?? '')
  if (words !== undefined) text = addQuote(text, words)
  return typeof add === 'string' ? addNote(text, add) : text
}

export function editSlideNotes(doc: CanvasDoc, args: Record<string, unknown>): ToolOutcome {
  const card = deckCard(doc, args.id)
  const entries = (records(args.slides) ?? fail('slides must be a list of objects')).slice(0, MAX_EDITS)
  const before = deckOf(card)
  const count = before.slides.length
  let next = doc
  const problems: string[] = []
  for (const entry of entries) {
    const n = entry.slide
    if (!finite(n) || !Number.isInteger(n) || n < 1 || n > count) {
      problems.push(`there is no slide ${String(n)}; slides are numbered 1 to ${count}`)
      continue
    }
    const now = deckOf(next.cards.find((c) => c.id === card.id) ?? card)
    const notes = edited(entry, now.slides[n - 1])
    if (typeof notes !== 'string') {
      problems.push(notes.problem)
      continue
    }
    const changed = setSlideNotes(next, card.id, n - 1, notes)
    if (changed === next) problems.push(`slide ${n}: that leaves its notes as they were`)
    else if (capNotes(notes.trimEnd()) !== notes.trimEnd())
      problems.push(`slide ${n}: the notes were cut to ${MAX_NOTES} characters`)
    next = changed
  }
  const after = deckOf(next.cards.find((c) => c.id === card.id) ?? card)
  const written = after.slides.flatMap((s, i) => (s.notes === before.slides[i].notes ? [] : [i + 1]))
  const shown = shownSlide(before) + 1
  if (written.length > 0 && !written.includes(shown)) next = flipDeck(next, card.id, Math.min(...written) - 1)
  const which = written.length === 1 ? `slide ${written[0]}` : `${written.length} slides`
  return {
    doc: next,
    result: JSON.stringify({ written, ...(problems.length > 0 ? { problems } : {}) }),
    summary: written.length === 0 ? 'No slide notes changed' : `Edited the notes of ${which}`,
    details: written.length === 0 ? [] : [`${named(card)} (deck)`],
  }
}

const cut = (text: string, max: number) =>
  text.length <= max ? text : `${text.slice(0, max)}… (cut here; read_slides has it all)`

/** A selected deck in the request: its name and the slide shown, with that slide's text, highlights and notes. */
export function deckContext(card: CanvasCard): string {
  const deck = deckOf(card)
  const at = shownSlide(deck)
  const slide = deck.slides[at]
  const text = slideText(slide)
  const marks = slideHighlights(slide).map((h) => `- ${h.replace(/\s+/g, ' ')}`)
  return [
    card.text,
    `Shown: slide ${at + 1} of ${deck.slides.length}.`,
    text === '' ? 'It has no text Wis can read.' : `Its text:\n${cut(text, CONTEXT_TEXT)}`,
    ...(marks.length > 0 ? [`Its highlights:\n${cut(marks.join('\n'), CONTEXT_MARKS)}`] : []),
    slide.notes ? `Its notes:\n${cut(slide.notes, CONTEXT_NOTES)}` : 'It has no notes.',
  ].join('\n')
}
