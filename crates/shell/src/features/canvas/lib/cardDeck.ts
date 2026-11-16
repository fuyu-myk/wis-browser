/** A deck card's record: its slides as stored pictures, their text and notes. */

import { readImage, type CardImage } from '@/features/canvas/lib/cardImage'

/** A line of a slide's text: left, top, width and height as fractions of the slide, then the text. */
export type SlideLine = [number, number, number, number, string]

export interface DeckSlide {
  image: CardImage
  lines?: SlideLine[]
  notes?: string
}

export interface CardDeck {
  slides: DeckSlide[]
  /** The slide shown. */
  at?: number
  /** Pages in the file when it had more than a deck keeps. */
  total?: number
}

export const MAX_SLIDES = 120
export const MAX_NOTES = 10_000
const MAX_LINES = 60
const MAX_LINE_CHARS = 240

/** The deck card's parts as deck.css lays them out. */
export const DECK_WIDTH = 720
export const DECK_HEAD = 34
export const DECK_LIST = 112
export const DECK_GAP = 10
export const DECK_NOTES = 112
export const MIN_DECK_HEIGHT = 240
const BORDERS = 2

const finite = (n: unknown): n is number => typeof n === 'number' && Number.isFinite(n)
const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v)
const unit = (n: number) => Math.min(1, Math.max(0, n))

/** Notes within `MAX_NOTES` characters, counted as Rust counts them. */
export const capNotes = (notes: string): string =>
  notes.length <= MAX_NOTES ? notes : Array.from(notes).slice(0, MAX_NOTES).join('')

function readLine(raw: unknown): SlideLine | null {
  if (!Array.isArray(raw) || raw.length !== 5) return null
  const [x, y, w, h, text] = raw as unknown[]
  if (!finite(x) || !finite(y) || !finite(w) || !finite(h) || typeof text !== 'string' || text === '') return null
  return [unit(x), unit(y), unit(w), unit(h), text.slice(0, MAX_LINE_CHARS)]
}

function readSlide(raw: unknown): DeckSlide | null {
  if (!isRecord(raw)) return null
  const image = readImage(raw.image)
  if (!image) return null
  const slide: DeckSlide = { image }
  if (Array.isArray(raw.lines)) {
    const lines = raw.lines.slice(0, MAX_LINES).map(readLine).filter((l): l is SlideLine => l !== null)
    if (lines.length > 0) slide.lines = lines
  }
  if (typeof raw.notes === 'string' && raw.notes.trim() !== '') slide.notes = capNotes(raw.notes)
  return slide
}

export function readDeck(raw: unknown): CardDeck | null {
  if (!isRecord(raw) || !Array.isArray(raw.slides)) return null
  const slides: DeckSlide[] = []
  for (const entry of raw.slides) {
    const slide = readSlide(entry)
    if (slide) slides.push(slide)
    if (slides.length === MAX_SLIDES) break
  }
  if (slides.length === 0) return null
  const deck: CardDeck = { slides }
  if (finite(raw.at)) deck.at = Math.min(slides.length - 1, Math.max(0, Math.round(raw.at)))
  if (finite(raw.total) && Number.isInteger(raw.total) && raw.total > slides.length) deck.total = raw.total
  return deck
}

/** Width the shown slide takes in a deck card `w` wide. */
export const slideWidth = (w: number): number => Math.max(1, w - BORDERS - DECK_LIST - 3 * DECK_GAP)

/** The height that shows a slide of `image`'s proportions whole above its notes. */
export const deckHeight = (w: number, image: { w: number; h: number }): number =>
  Math.round(BORDERS + DECK_HEAD + (slideWidth(w) * image.h) / image.w + 3 * DECK_GAP + DECK_NOTES)
