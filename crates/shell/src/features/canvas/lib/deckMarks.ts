/**
 * Highlights on a deck's slide: runs of its text lines painted over the
 * picture, kept with the slide.
 */

import type { SlideLine } from '@/features/canvas/lib/cardDeck'
import type { TextPoint } from '@/features/canvas/lib/deckQuote'

/** First line, offset in it, last line, and the offset the mark ends before, in UTF-16 units as the DOM counts. */
export type SlideMark = [number, number, number, number]

export type MarkEdit = (marks: readonly SlideMark[]) => readonly SlideMark[]

/** Left, top, width and height as fractions of the slide. */
export interface MarkBox {
  x: number
  y: number
  w: number
  h: number
}

export const MAX_MARKS = 200

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n))
const int = (n: unknown): n is number => typeof n === 'number' && Number.isInteger(n)
const before = (a: TextPoint, b: TextPoint) => a.line < b.line || (a.line === b.line && a.offset < b.offset)
const startOf = (mark: SlideMark): TextPoint => ({ line: mark[0], offset: mark[1] })
const endOf = (mark: SlideMark): TextPoint => ({ line: mark[2], offset: mark[3] })
const BLANK = /\s/

/** The mark between two points of the lines, without the spaces at either end; null when that leaves nothing. */
export function markOf(lines: readonly SlideLine[], a: TextPoint, b: TextPoint): SlideMark | null {
  if (lines.length === 0) return null
  const within = (p: TextPoint): TextPoint => {
    const line = clamp(p.line, 0, lines.length - 1)
    return { line, offset: clamp(p.offset, 0, lines[line][4].length) }
  }
  let [start, end] = before(b, a) ? [within(b), within(a)] : [within(a), within(b)]
  while (before(start, end)) {
    const text = lines[start.line][4]
    if (start.offset >= text.length) start = { line: start.line + 1, offset: 0 }
    else if (BLANK.test(text[start.offset])) start = { line: start.line, offset: start.offset + 1 }
    else break
  }
  while (before(start, end)) {
    if (end.offset <= 0) end = { line: end.line - 1, offset: lines[end.line - 1][4].length }
    else if (BLANK.test(lines[end.line][4][end.offset - 1])) end = { line: end.line, offset: end.offset - 1 }
    else break
  }
  return before(start, end) ? [start.line, start.offset, end.line, end.offset] : null
}

/** Marks in reading order, those that overlap or touch joined into one. */
function join(marks: readonly SlideMark[]): SlideMark[] {
  const sorted = [...marks].sort((a, b) => a[0] - b[0] || a[1] - b[1])
  const out: SlideMark[] = []
  for (const mark of sorted) {
    const last = out[out.length - 1]
    if (!last || before(endOf(last), startOf(mark))) out.push(mark)
    else if (before(endOf(last), endOf(mark))) out[out.length - 1] = [last[0], last[1], mark[2], mark[3]]
  }
  return out
}

/** The marks with `mark` added; the same marks when that would pass the limit. */
export function addMark(marks: readonly SlideMark[], mark: SlideMark): readonly SlideMark[] {
  const joined = join([...marks, mark])
  return joined.length > MAX_MARKS ? marks : joined
}

export const sameMark = (a: SlideMark, b: SlideMark): boolean => a.every((n, i) => n === b[i])

export const removeMark = (marks: readonly SlideMark[], mark: SlideMark): SlideMark[] =>
  marks.filter((m) => !sameMark(m, mark))

/** A slide's stored marks that fit its lines, joined, at most the limit. */
export function readMarks(raw: unknown, lines: readonly SlideLine[]): SlideMark[] {
  if (!Array.isArray(raw)) return []
  const fits = (line: unknown, offset: unknown) =>
    int(line) && int(offset) && line >= 0 && line < lines.length && offset >= 0 && offset <= lines[line][4].length
  const marks = raw.slice(0, MAX_MARKS).flatMap((m: unknown): SlideMark[] => {
    if (!Array.isArray(m) || m.length !== 4 || !fits(m[0], m[1]) || !fits(m[2], m[3])) return []
    const mark: SlideMark = [m[0], m[1], m[2], m[3]]
    return before(startOf(mark), endOf(mark)) ? [mark] : []
  })
  return join(marks)
}

/**
 * Where a mark lies over the slide: a box a line, as wide as the text marked
 * on it. `measure` gives a text's width in the font the lines are laid out in.
 */
export function markBoxes(lines: readonly SlideLine[], mark: SlideMark, measure: (text: string) => number): MarkBox[] {
  const boxes: MarkBox[] = []
  for (let n = mark[0]; n <= mark[2] && n < lines.length; n++) {
    const [x, y, w, h, text] = lines[n]
    const lo = n === mark[0] ? mark[1] : 0
    const hi = n === mark[2] ? mark[3] : text.length
    if (hi <= lo) continue
    const whole = measure(text)
    const share = (end: number) => (whole > 0 ? measure(text.slice(0, end)) / whole : end / text.length)
    const left = share(lo)
    boxes.push({ x: x + w * left, y, w: w * (share(hi) - left), h })
  }
  return boxes
}

/** The mark under a point of the slide, or -1. */
export function markAt(
  lines: readonly SlideLine[],
  marks: readonly SlideMark[],
  point: { x: number; y: number },
  measure: (text: string) => number,
): number {
  return marks.findIndex((mark) =>
    markBoxes(lines, mark, measure).some(
      (b) => point.x >= b.x && point.x <= b.x + b.w && point.y >= b.y && point.y <= b.y + b.h,
    ),
  )
}

/** How much of a box must lie inside a part for the box to go with it. */
const INSIDE = 0.9

function holds([x, y, w, h]: readonly number[], b: MarkBox): boolean {
  const across = Math.min(x + w, b.x + b.w) - Math.max(x, b.x)
  const down = Math.min(y + h, b.y + b.h) - Math.max(y, b.y)
  return b.w > 0 && b.h > 0 && across > 0 && down > 0 && across * down >= INSIDE * b.w * b.h
}

/**
 * Mark boxes split by the build part each lies inside, the smallest that holds it, placed
 * within that part; the rest stay with the slide.
 */
export function marksByPart(
  boxes: readonly MarkBox[],
  parts: readonly { at: readonly [number, number, number, number] }[],
): { base: MarkBox[]; parts: MarkBox[][] } {
  const base: MarkBox[] = []
  const placed: MarkBox[][] = parts.map(() => [])
  for (const b of boxes) {
    let owner = -1
    parts.forEach(({ at }, i) => {
      if (holds(at, b) && (owner < 0 || at[2] * at[3] < parts[owner].at[2] * parts[owner].at[3])) owner = i
    })
    if (owner < 0) {
      base.push(b)
      continue
    }
    const [x, y, w, h] = parts[owner].at
    placed[owner].push({ x: (b.x - x) / w, y: (b.y - y) / h, w: b.w / w, h: b.h / h })
  }
  return { base, parts: placed }
}
