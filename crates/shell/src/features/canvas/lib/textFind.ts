/**
 * Text folded for find, case, accents and runs of white space aside, and where each match lies in
 * the text as written.
 */

import { fold } from '@/features/canvas/lib/canvasFind'

export interface Folded {
  text: string
  from: number[] | null
  to: number[] | null
}

const PLAIN = /^[\x20-\x7e]*$/
const SPACES = /\s{2}/
const SPACE = /\s/

export function foldText(text: string): Folded {
  if (PLAIN.test(text) && !SPACES.test(text)) return { text: text.toLowerCase(), from: null, to: null }
  let out = ''
  const from: number[] = []
  const to: number[] = []
  let at = 0
  let spaced = false
  for (const ch of text) {
    const end = at + ch.length
    const folded = SPACE.test(ch) ? (spaced ? '' : ' ') : fold(ch)
    spaced = SPACE.test(ch)
    if (folded === '' && to.length > 0) to[to.length - 1] = end
    for (let i = 0; i < folded.length; i++) {
      from.push(at)
      to.push(end)
    }
    out += folded
    at = end
  }
  return { text: out, from, to }
}

/** The query as find compares it, or '' when it is blank. */
export const foldQuery = (query: string): string => (query.trim() === '' ? '' : foldText(query).text)

/** Where `q` lies in the source of `folded`, each match a start and an end, at most `most`. */
export function placesIn(folded: Folded, q: string, most = Infinity): Array<[number, number]> {
  const places: Array<[number, number]> = []
  if (q === '') return places
  const { text, from, to } = folded
  for (let at = text.indexOf(q); at >= 0 && places.length < most; at = text.indexOf(q, at + q.length)) {
    const last = at + q.length - 1
    places.push(from && to ? [from[at], to[last]] : [at, last + 1])
  }
  return places
}

export function pieceAt(starts: readonly number[], at: number): number {
  let lo = 0
  let hi = starts.length - 1
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1
    if (starts[mid] <= at) lo = mid
    else hi = mid - 1
  }
  return lo
}
