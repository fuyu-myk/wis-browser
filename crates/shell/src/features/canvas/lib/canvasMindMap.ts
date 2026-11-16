/** Mind-map keys: a card's parent and children by its arrows, and where a new child or sibling goes. */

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

/** The card added and, given a parent, joined to it. */
export function withMindCard(doc: CanvasDoc, card: CanvasCard, parent: string | null): CanvasDoc {
  const added = addCard(doc, card)
  return parent ? addEdge(added, parent, card.id) : added
}
