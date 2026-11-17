/**
 * Presenting a deck: the keys that move through it, where they lead, and
 * which card F presents.
 */

import type { CanvasDoc } from '@/features/canvas/lib/canvas'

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

/** The slide a move leads to, kept within the deck's `total` slides. */
export function showStep(at: number, total: number, move: ShowMove): number {
  const last = Math.max(0, total - 1)
  if (move === 'first') return 0
  if (move === 'last') return last
  return Math.min(last, Math.max(0, at + (move === 'next' ? 1 : -1)))
}

/** The deck F presents. */
export function soleDeck(doc: CanvasDoc, selection: readonly string[]): string | null {
  if (selection.length !== 1) return null
  const card = doc.cards.find((c) => c.id === selection[0])
  return card?.deck && card.collapsed === undefined && card.deck.slides.length > 0 ? card.id : null
}
