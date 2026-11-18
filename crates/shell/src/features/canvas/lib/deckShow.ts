/**
 * Presenting a deck: the keys that move through it, where they lead through
 * its slides and their builds, and which card F presents.
 */

import type { CanvasDoc } from '@/features/canvas/lib/canvas'
import type { DeckSlide, SlideLayer } from '@/features/canvas/lib/cardDeck'

export type ShowMove = 'next' | 'back' | 'first' | 'last'
export type ShowKey = ShowMove | 'leave' | 'full'

const MOVES: ReadonlyMap<string, ShowMove> = new Map([
  ['ArrowRight', 'next'],
  ['ArrowDown', 'next'],
  [' ', 'next'],
  ['PageDown', 'next'],
  ['ArrowLeft', 'back'],
  ['ArrowUp', 'back'],
  ['PageUp', 'back'],
  ['Home', 'first'],
  ['End', 'last'],
])

interface Press {
  key: string
  metaKey: boolean
  ctrlKey: boolean
  altKey: boolean
}

/** What a key does while presenting; null leaves it to the page. */
export function showKey(e: Press): ShowKey | null {
  if (e.metaKey || e.ctrlKey || e.altKey) return null
  if (e.key === 'Escape') return 'leave'
  if (e.key === 'f' || e.key === 'F') return 'full'
  return MOVES.get(e.key) ?? null
}

/** A place in a presentation: the slide, and how many of its clicks have played. */
export interface ShowPlace {
  at: number
  step: number
}

/** Clicks a slide's builds take; none without builds. */
export const stepsOf = (slide: DeckSlide | undefined): number => slide?.build?.steps ?? 0

/**
 * Where a move leads: on plays the slide's next build before the next slide;
 * back undoes one, then shows the slide before complete; End shows the last
 * slide complete.
 */
export function showMove(slides: readonly DeckSlide[], place: ShowPlace, move: ShowMove): ShowPlace {
  const last = Math.max(0, slides.length - 1)
  const at = Math.min(last, Math.max(0, place.at))
  const step = Math.min(stepsOf(slides[at]), Math.max(0, place.step))
  if (move === 'first') return { at: 0, step: 0 }
  if (move === 'last') return { at: last, step: stepsOf(slides[last]) }
  if (move === 'next') {
    if (step < stepsOf(slides[at])) return { at, step: step + 1 }
    return at < last ? { at: at + 1, step: 0 } : { at, step }
  }
  if (step > 0) return { at, step: step - 1 }
  return at > 0 ? { at: at - 1, step: stepsOf(slides[at - 1]) } : { at, step }
}

/** Whether a move from `from` to `to` brings a slide on with its transition. */
export const passes = (slides: readonly DeckSlide[], from: ShowPlace, to: ShowPlace, move: ShowMove): boolean =>
  move === 'next' && to.at !== from.at && slides[to.at]?.transition !== undefined

/** Whether a part of a slide shows once `step` clicks have played. */
export const partShown = (layer: SlideLayer, step: number): boolean =>
  layer.from <= step && (layer.until === undefined || step < layer.until)

/** The deck F presents. */
export function soleDeck(doc: CanvasDoc, selection: readonly string[]): string | null {
  if (selection.length !== 1) return null
  const card = doc.cards.find((c) => c.id === selection[0])
  return card?.deck && card.collapsed === undefined && card.deck.slides.length > 0 ? card.id : null
}
