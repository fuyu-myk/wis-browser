/** Mind-map keys: a card's parent and children by its arrows, where a new child or sibling goes, and where the arrow keys move the selection. */

import { addCard, addEdge, CARD_WIDTH, type CanvasCard, type CanvasDoc } from '@/features/canvas/lib/canvas'

/** Room between a parent and its children, and between cards in a column. */
const CHILD_GAP = 80
const SIBLING_GAP = 24
/** A new note's height before it has text. */
const NEW_HEIGHT = 45

/** Tab makes a child, Enter or Cmd+Enter a sibling. */
export type Next = 'child' | 'sibling'

type HeightOf = (card: CanvasCard) => number
type Point = { x: number; y: number }

/** The card an arrow leads into `id` from, if any. */
export function parentOf(doc: CanvasDoc, id: string): string | null {
  const known = new Set(doc.cards.map((c) => c.id))
  return doc.edges.find((e) => e.to === id && known.has(e.from))?.from ?? null
}

/** The cards `id`'s arrows lead to, top first. */
export function childrenOf(doc: CanvasDoc, id: string): CanvasCard[] {
  const to = new Set(doc.edges.filter((e) => e.from === id).map((e) => e.to))
  return doc.cards.filter((c) => to.has(c.id)).sort((a, b) => a.y - b.y || a.x - b.x)
}

/** `at` moved down until a new note there overlaps no card. */
function clearBelow(doc: CanvasDoc, at: Point, heightOf: HeightOf): Point {
  let y = at.y
  for (let tries = 0; tries <= doc.cards.length; tries++) {
    const hit = doc.cards.filter(
      (c) => c.x < at.x + CARD_WIDTH && at.x < c.x + c.w && c.y < y + NEW_HEIGHT && y < c.y + heightOf(c),
    )
    if (hit.length === 0) break
    y = Math.max(...hit.map((c) => c.y + heightOf(c))) + SIBLING_GAP
  }
  return { x: at.x, y }
}

/** Right of the parent, level with its top for a first child, else under the lowest child. */
export function childSpot(doc: CanvasDoc, parent: string, heightOf: HeightOf): Point {
  const card = doc.cards.find((c) => c.id === parent)
  if (!card) return { x: 0, y: 0 }
  const kids = childrenOf(doc, parent)
  const y = kids.length > 0 ? Math.max(...kids.map((k) => k.y + heightOf(k))) + SIBLING_GAP : card.y
  return clearBelow(doc, { x: card.x + card.w + CHILD_GAP, y }, heightOf)
}

/** Under the card, in its column. */
export function siblingSpot(doc: CanvasDoc, id: string, heightOf: HeightOf): Point {
  const card = doc.cards.find((c) => c.id === id)
  if (!card) return { x: 0, y: 0 }
  return clearBelow(doc, { x: card.x, y: card.y + heightOf(card) + SIBLING_GAP }, heightOf)
}

/** Which way an arrow key moves the selection. */
export type Way = 'left' | 'right' | 'up' | 'down'

const middleOf = (card: CanvasCard, heightOf: HeightOf): Point => ({ x: card.x + card.w / 2, y: card.y + heightOf(card) / 2 })

/** The child most level with `card`. */
function levelChild(doc: CanvasDoc, card: CanvasCard, heightOf: HeightOf): string | null {
  const y = middleOf(card, heightOf).y
  let best: string | null = null
  let gap = Infinity
  for (const kid of childrenOf(doc, card.id)) {
    const off = Math.abs(middleOf(kid, heightOf).y - y)
    if (off < gap) [best, gap] = [kid.id, off]
  }
  return best
}

/** The sibling before (-1) or after (1) `id` under its parent. */
function siblingOf(doc: CanvasDoc, id: string, by: 1 | -1): string | null {
  const parent = parentOf(doc, id)
  if (!parent) return null
  const kids = childrenOf(doc, parent)
  return kids[kids.findIndex((k) => k.id === id) + by]?.id ?? null
}

/** The card nearest `card` that way, within 45 degrees of straight on; a straighter card beats a nearer one. */
function nearestThatWay(doc: CanvasDoc, card: CanvasCard, way: Way, heightOf: HeightOf): string | null {
  const from = middleOf(card, heightOf)
  let best: string | null = null
  let score = Infinity
  for (const other of doc.cards) {
    if (other.id === card.id) continue
    const to = middleOf(other, heightOf)
    const [dx, dy] = [to.x - from.x, to.y - from.y]
    const ahead = way === 'left' ? -dx : way === 'right' ? dx : way === 'up' ? -dy : dy
    const aside = Math.abs(way === 'left' || way === 'right' ? dy : dx)
    if (ahead <= 0 || aside > ahead || ahead + 2 * aside >= score) continue
    best = other.id
    score = ahead + 2 * aside
  }
  return best
}

/** Where an arrow key takes the selection: left to the parent, right to a child, up or down to a sibling, else to the nearest card that way. */
export function stepTo(doc: CanvasDoc, id: string, way: Way, heightOf: HeightOf): string | null {
  const card = doc.cards.find((c) => c.id === id)
  if (!card) return null
  const linked =
    way === 'left'
      ? parentOf(doc, id)
      : way === 'right'
        ? levelChild(doc, card, heightOf)
        : siblingOf(doc, id, way === 'up' ? -1 : 1)
  return linked ?? nearestThatWay(doc, card, way, heightOf)
}

/** The card added and, given a parent, joined to it. */
export function withMindCard(doc: CanvasDoc, card: CanvasCard, parent: string | null): CanvasDoc {
  const added = addCard(doc, card)
  return parent ? addEdge(added, parent, card.id) : added
}
