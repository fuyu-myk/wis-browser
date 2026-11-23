/** A deck card's record: its slides as stored pictures, their text and notes. */

import { readImage, type CardImage } from '@/features/canvas/lib/cardImage'
import { readMarks, type SlideMark } from '@/features/canvas/lib/deckMarks'

/** A line of a slide's text: left, top, width and height as fractions of the slide, then the text. */
export type SlideLine = [number, number, number, number, string]

/** The side of the slide `[x, y]` points at, each -1, 0 or 1. */
export type Side = [number, number]

/** How a part comes or goes, and when: milliseconds after its click, and how long it takes. */
export type Motion = { at: number; dur: number } & (
  | { effect: 'appear' | 'fade' }
  | { effect: 'fly' | 'wipe'; side: Side }
  | { effect: 'zoom'; scale: number; fade: boolean }
)

export type SlideTransition = { dur: number } & ({ effect: 'fade' } | { effect: 'push' | 'wipe'; toward: Side })

/** A part of a slide that comes or goes at a click, drawn alone over a clear ground. */
export interface SlideLayer {
  image: CardImage
  /** Left, top, width and height as fractions of the slide. */
  at: [number, number, number, number]
  /** The click it appears at; 0 is on arriving at the slide. */
  from: number
  /** The click it leaves at. */
  until?: number
  enter?: Motion
  leave?: Motion
}

/** A slide's builds: the slide without its animated parts, and those parts. */
export interface SlideBuild {
  /** Clicks before the slide is complete. */
  steps: number
  base: CardImage
  layers: SlideLayer[]
}

export interface DeckSlide {
  image: CardImage
  lines?: SlideLine[]
  marks?: SlideMark[]
  notes?: string
  build?: SlideBuild
  transition?: SlideTransition
}

/** The kind of file a deck came from. */
export type DeckKind = 'pdf' | 'pptx' | 'ppt' | 'docx' | 'doc'

export interface CardDeck {
  slides: DeckSlide[]
  /** Unknown for decks kept before it was. */
  kind?: DeckKind
  /** The slide shown. */
  at?: number
  /** Pages in the file when it had more than a deck keeps. */
  total?: number
}

export const MAX_SLIDES = 120
export const MAX_NOTES = 10_000
const MAX_LINES = 100
const MAX_LINE_CHARS = 240
const MAX_STEPS = 60
const MAX_LAYERS = 40
const MAX_AT = 60_000
const MAX_DUR = 20_000
const MAX_SCALE = 4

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

/** A page's text lines, those that read, at most a page's worth. */
export const readLines = (raw: unknown): SlideLine[] =>
  Array.isArray(raw) ? raw.slice(0, MAX_LINES).map(readLine).filter((l): l is SlideLine => l !== null) : []

const isStep = (n: unknown, steps: number): n is number =>
  typeof n === 'number' && Number.isInteger(n) && n >= 0 && n <= steps

const within = (n: unknown, most: number): n is number =>
  typeof n === 'number' && Number.isInteger(n) && n >= 0 && n <= most

function readSide(raw: unknown, straight: boolean): Side | null {
  if (!Array.isArray(raw) || raw.length !== 2) return null
  const [x, y] = raw as unknown[]
  const unit = (n: unknown): n is number => n === -1 || n === 0 || n === 1
  if (!unit(x) || !unit(y) || (x === 0 && y === 0) || (straight && x !== 0 && y !== 0)) return null
  return [x, y]
}

/** A motion Wis can play, or none. */
function readMotion(raw: unknown): Motion | undefined {
  if (!isRecord(raw)) return undefined
  const { at, dur, effect, scale, fade } = raw
  if (!within(at, MAX_AT) || !within(dur, MAX_DUR)) return undefined
  if (effect === 'appear' || effect === 'fade') return { effect, at, dur }
  if (effect === 'fly' || effect === 'wipe') {
    const side = readSide(raw.side, effect === 'wipe')
    return side ? { effect, side, at, dur } : undefined
  }
  if (effect === 'zoom' && finite(scale) && scale >= 0 && scale <= MAX_SCALE && typeof fade === 'boolean') {
    return { effect, scale, fade, at, dur }
  }
  return undefined
}

/** A transition Wis can play, or none. */
function readTransition(raw: unknown): SlideTransition | undefined {
  if (!isRecord(raw) || !within(raw.dur, MAX_DUR)) return undefined
  const { dur, effect } = raw
  if (effect === 'fade') return { effect, dur }
  if (effect !== 'push' && effect !== 'wipe') return undefined
  const toward = readSide(raw.toward, true)
  return toward ? { effect, toward, dur } : undefined
}

function readLayer(raw: unknown, steps: number): SlideLayer | null {
  if (!isRecord(raw) || !Array.isArray(raw.at) || raw.at.length !== 4 || !isStep(raw.from, steps)) return null
  const image = readImage(raw.image)
  const [x, y, w, h] = raw.at as unknown[]
  if (!image || ![x, y, w, h].every((n) => finite(n) && n >= 0 && n <= 1)) return null
  const at: SlideLayer['at'] = [x as number, y as number, w as number, h as number]
  if (at[2] <= 0 || at[3] <= 0 || at[0] + at[2] > 1.001 || at[1] + at[3] > 1.001) return null
  const { from, until } = raw
  if (until !== undefined && !(isStep(until, steps) && until > from)) return null
  const layer: SlideLayer = until === undefined ? { image, at, from } : { image, at, from, until }
  const enter = readMotion(raw.enter)
  const leave = readMotion(raw.leave)
  if (enter) layer.enter = enter
  if (leave) layer.leave = leave
  return layer
}

/** A build whole, or none: its base lacks every part, so one part lost would leave the slide incomplete. */
function readBuild(raw: unknown): SlideBuild | null {
  if (!isRecord(raw) || !isStep(raw.steps, MAX_STEPS) || !Array.isArray(raw.layers)) return null
  if (raw.layers.length === 0 || raw.layers.length > MAX_LAYERS) return null
  const base = readImage(raw.base)
  const steps = raw.steps
  const layers = raw.layers.map((layer) => readLayer(layer, steps))
  return base && layers.every((layer) => layer !== null) ? { steps, base, layers: layers as SlideLayer[] } : null
}

function readSlide(raw: unknown): DeckSlide | null {
  if (!isRecord(raw)) return null
  const image = readImage(raw.image)
  if (!image) return null
  const slide: DeckSlide = { image }
  const lines = readLines(raw.lines)
  if (lines.length > 0) slide.lines = lines
  const marks = readMarks(raw.marks, lines)
  if (marks.length > 0) slide.marks = marks
  if (typeof raw.notes === 'string' && raw.notes.trim() !== '') slide.notes = capNotes(raw.notes)
  const build = readBuild(raw.build)
  if (build) slide.build = build
  const transition = readTransition(raw.transition)
  if (transition) slide.transition = transition
  return slide
}

const KINDS: ReadonlySet<unknown> = new Set<DeckKind>(['pdf', 'pptx', 'ppt', 'docx', 'doc'])

export const deckUnit = (deck: Pick<CardDeck, 'kind'>): 'slide' | 'page' =>
  deck.kind === undefined || deck.kind === 'pptx' || deck.kind === 'ppt' ? 'slide' : 'page'

export const DeckUnit = (deck: Pick<CardDeck, 'kind'>): 'Slide' | 'Page' => (deckUnit(deck) === 'page' ? 'Page' : 'Slide')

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
  if (KINDS.has(raw.kind)) deck.kind = raw.kind as DeckKind
  if (finite(raw.at)) deck.at = Math.min(slides.length - 1, Math.max(0, Math.round(raw.at)))
  if (finite(raw.total) && Number.isInteger(raw.total) && raw.total > slides.length) deck.total = raw.total
  return deck
}

/** Width the shown slide takes in a deck card `w` wide. */
export const slideWidth = (w: number): number => Math.max(1, w - BORDERS - DECK_LIST - 3 * DECK_GAP)

/** The height that shows a slide of `image`'s proportions whole above its notes. */
export const deckHeight = (w: number, image: { w: number; h: number }): number =>
  Math.round(BORDERS + DECK_HEAD + (slideWidth(w) * image.h) / image.w + 3 * DECK_GAP + DECK_NOTES)
