/**
 * Deck cards: a PDF, PowerPoint or Word file opened as pages. Rust draws the pages and keeps their
 * pictures; the card holds their ids, each slide's text and notes, and which
 * slide it shows. Flipping is not an undo step; notes and highlights are.
 */

import { MAX_CARD_HEIGHT, MAX_IMAGE_NAME, updateCard, type CanvasCard, type CanvasDoc } from '@/features/canvas/lib/canvas'
import {
  capNotes,
  DECK_WIDTH,
  deckHeight,
  MIN_DECK_HEIGHT,
  readDeck,
  slideWidth,
  type CardDeck,
  type DeckKind,
  type DeckSlide,
} from '@/features/canvas/lib/cardDeck'
import type { Way } from '@/features/canvas/lib/canvasMindMap'
import type { SlideMark } from '@/features/canvas/lib/deckMarks'

export * from '@/features/canvas/lib/cardDeck'

/** The longest side of a slide's stored preview, as Rust draws it. */
export const SLIDE_PREVIEW_SIDE = 400

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n))

const PPTX = 'application/vnd.openxmlformats-officedocument.presentationml.presentation'
const PPT = 'application/vnd.ms-powerpoint'
const DOCX = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document'
const DOC = 'application/msword'

/** The kind of deck a file opens as, if any. */
export function deckKind(file: { type: string; name: string }): DeckKind | null {
  if (file.type === 'application/pdf' || /\.pdf$/i.test(file.name)) return 'pdf'
  if (file.type === PPTX || /\.pptx$/i.test(file.name)) return 'pptx'
  if (file.type === PPT || /\.(ppt|pps|pot)$/i.test(file.name)) return 'ppt'
  if (file.type === DOCX || /\.docx$/i.test(file.name)) return 'docx'
  if (file.type === DOC || /\.doc$/i.test(file.name)) return 'doc'
  return null
}

export const isDeckFile = (file: { type: string; name: string }): boolean => deckKind(file) !== null

export function deckName(file: string): string {
  const name = file.trim().replace(/\.[a-z0-9]+$/i, '').replace(/\s+/g, ' ').trim()
  return name === '' ? 'Deck' : Array.from(name).slice(0, MAX_IMAGE_NAME).join('')
}

const UNREADABLE = 'Wis could not open that file.'

export interface OpenedDeck {
  deck: CardDeck
  /** Why the rest of the file did not open, when it stopped short. */
  stopped?: string
}

/** The deck Rust opened, checked like a stored one; throws why when none opened. */
export function deckFromReply(reply: unknown): OpenedDeck {
  const fields = typeof reply === 'object' && reply !== null ? (reply as { status?: unknown; stopped?: unknown }) : {}
  if (fields.status === 'locked') throw new Error('That PDF is locked with a password.')
  const deck = fields.status === 'opened' ? readDeck(reply) : null
  if (!deck) throw new Error(UNREADABLE)
  return typeof fields.stopped === 'string' ? { deck, stopped: fields.stopped.slice(0, 200) } : { deck }
}

export const shownSlide = (deck: CardDeck): number => clamp(deck.at ?? 0, 0, deck.slides.length - 1)

/** A new deck card centred on `at`, sized to show its first slide whole. */
export function deckCard(id: string, at: { x: number; y: number }, name: string, deck: CardDeck): CanvasCard {
  const w = DECK_WIDTH
  const h = clamp(deckHeight(w, deck.slides[0].image), MIN_DECK_HEIGHT, MAX_CARD_HEIGHT)
  return { id, x: at.x - w / 2, y: at.y - h / 2, w, h, text: name, kind: 'deck', deck }
}

function withDeck(doc: CanvasDoc, id: string, change: (deck: CardDeck) => CardDeck): CanvasDoc {
  const card = doc.cards.find((c) => c.id === id)
  if (!card?.deck) return doc
  const deck = change(card.deck)
  return deck === card.deck ? doc : updateCard(doc, id, { deck })
}

export function flipDeck(doc: CanvasDoc, id: string, at: number): CanvasDoc {
  return withDeck(doc, id, (deck) =>
    at < 0 || at >= deck.slides.length || at === shownSlide(deck) ? deck : { ...deck, at },
  )
}

/** The next or previous slide; null past either end, or for a collapsed deck. */
export function stepDeck(doc: CanvasDoc, id: string, by: 1 | -1): CanvasDoc | null {
  const card = doc.cards.find((c) => c.id === id)
  const deck = card?.collapsed ? undefined : card?.deck
  if (!deck) return null
  const at = shownSlide(deck) + by
  return at < 0 || at >= deck.slides.length ? null : flipDeck(doc, id, at)
}

/** An arrow key on a deck: left and up go back, right and down on; null past either end. */
export const deckStep = (doc: CanvasDoc, id: string, way: Way): CanvasDoc | null =>
  stepDeck(doc, id, way === 'left' || way === 'up' ? -1 : 1)

export function setSlideNotes(doc: CanvasDoc, id: string, slide: number, notes: string): CanvasDoc {
  return withDeck(doc, id, (deck) => {
    const current = deck.slides[slide]
    if (!current) return deck
    const kept = notes.trim() === '' ? undefined : capNotes(notes.trimEnd())
    if (kept === current.notes?.trimEnd()) return deck
    const next: DeckSlide = { ...current }
    if (kept === undefined) delete next.notes
    else next.notes = kept
    return { ...deck, slides: deck.slides.map((s, i) => (i === slide ? next : s)) }
  })
}

const sameMarks = (a: readonly SlideMark[], b: readonly SlideMark[]) =>
  a.length === b.length && a.every((m, i) => m.every((n, k) => n === b[i][k]))

export function setSlideMarks(doc: CanvasDoc, id: string, slide: number, marks: readonly SlideMark[]): CanvasDoc {
  return withDeck(doc, id, (deck) => {
    const current = deck.slides[slide]
    if (!current || sameMarks(marks, current.marks ?? [])) return deck
    const next: DeckSlide = { ...current, marks: [...marks] }
    if (marks.length === 0) delete next.marks
    return { ...deck, slides: deck.slides.map((s, i) => (i === slide ? next : s)) }
  })
}

export const deckImageIds = (card: CanvasCard): string[] =>
  card.deck?.slides.flatMap((s) => [
    s.image.id,
    ...(s.build ? [s.build.base.id, ...s.build.layers.map((layer) => layer.image.id)] : []),
  ]) ?? []

/** Whether the shown slide is drawn with more pixels than its preview holds. */
export const slidesNeedFull = (card: CanvasCard, zoom: number, pixelRatio: number): boolean =>
  slideWidth(card.w) * zoom * pixelRatio > SLIDE_PREVIEW_SIDE
