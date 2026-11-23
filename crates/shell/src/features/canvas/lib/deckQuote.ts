/**
 * Quoting a slide: its text lines lie selectable over the picture, and the
 * text selected goes into the slide's notes as a Markdown quote.
 */

import type { SlideLine } from '@/features/canvas/lib/cardDeck'

/** A place in a slide's text: a line and a UTF-16 offset in it, as the DOM counts. */
export interface TextPoint {
  line: number
  offset: number
}

export interface Quote {
  /** The text selected, a line per slide line it took text from. */
  text: string
  first: number
  last: number
}

const LOW = 0.88
const ROOM = 0.85

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n))
const ahead = (a: TextPoint, b: TextPoint) => a.line < b.line || (a.line === b.line && a.offset <= b.offset)

/** How wide a gap between two pieces of a row must be, as a share of their height, to read as a space. */
const SPACE = 0.1

const sameRow = (a: SlideLine, b: SlideLine) => Math.abs(a[1] - b[1]) < Math.min(a[3], b[3]) / 2

/** What goes between two pieces quoted: a line break between rows, a space where the slide or the text shows one. */
export function joint(before: SlideLine, after: SlideLine, ratio: number, end: string, start: string): string {
  if (!sameRow(before, after)) return '\n'
  const gap = (after[0] - (before[0] + before[2])) * ratio
  return /\s$/.test(end) || /^\s/.test(start) || gap > SPACE * Math.min(before[3], after[3]) ? ' ' : ''
}

/**
 * The text between two points of a slide's lines, in reading order; null when none is selected.
 * `ratio` is the slide's width to its height, which gaps along a row are measured in.
 */
export function quoteOf(lines: readonly SlideLine[], ratio: number, a: TextPoint, b: TextPoint): Quote | null {
  if (lines.length === 0) return null
  const [start, end] = ahead(a, b) ? [a, b] : [b, a]
  const from = clamp(start.line, 0, lines.length - 1)
  const to = clamp(end.line, 0, lines.length - 1)
  let text = ''
  let first = -1
  let last = -1
  let before = ''
  for (let line = from; line <= to; line++) {
    const whole = lines[line][4]
    const lo = line === from ? clamp(start.offset, 0, whole.length) : 0
    const hi = line === to ? clamp(end.offset, 0, whole.length) : whole.length
    const slice = whole.slice(lo, hi)
    const piece = slice.replace(/\s+/g, ' ').trim()
    if (piece === '') continue
    if (last >= 0) text += joint(lines[last], lines[line], ratio, before, slice)
    else first = line
    text += piece
    last = line
    before = slice
  }
  return last < 0 ? null : { text, first, last }
}

/** The notes with `quote` added at the end as its own Markdown quote. */
export function addQuote(notes: string, quote: string): string {
  const block = quote
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line !== '')
    .map((line) => `> ${line}`)
    .join('\n')
  if (block === '') return notes
  return notes.trim() === '' ? block : `${notes.trimEnd()}\n\n${block}`
}

/**
 * The font that lays a line's text over it: `size` makes the text span the line and `leading`
 * makes its line box as tall as the line.
 */
export function lineFont(line: SlideLine, ratio: number, width: number): { size: number; leading: number } | null {
  const [, , w, h] = line
  const size = (w * ratio) / width
  return w > 0 && h > 0 && width > 0 && Number.isFinite(size) ? { size, leading: h / size } : null
}

export interface QuoteSpot {
  x: number
  y: number
  /** Beside the last line quoted (`y` its middle), below it, or above the first (`y` their edge). */
  side: 'beside' | 'below' | 'above'
}

/** Where the Quote button sits: beside the last line quoted, else under it, else above the first line. */
export function quoteSpot(lines: readonly SlideLine[], first: number, last: number): QuoteSpot {
  const [x, y, w, h] = lines[last]
  if (x + w <= ROOM) return { x: x + w, y: y + h / 2, side: 'beside' }
  if (y + h <= LOW) return { x, y: y + h, side: 'below' }
  const [topX, top] = lines[first]
  if (top >= 1 - LOW) return { x: topX, y: top, side: 'above' }
  return { x, y: LOW, side: 'below' }
}
