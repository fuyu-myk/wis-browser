/** A deck's page made into an image card of its own, captioned with the deck's name and the page, keeping its text. */

import { MAX_IMAGE_NAME, type Box, type CanvasCard, type CanvasDoc } from '@/features/canvas/lib/canvas'
import { DeckUnit, shownSlide } from '@/features/canvas/lib/canvasDeck'
import { cardSize } from '@/features/canvas/lib/canvasImages'
import { freeSpot, GAP } from '@/features/canvas/lib/canvasLayout'

const MAX_PROBES = 40_000

export function pageCaption(card: CanvasCard, slide: number): string {
  const page = ` · ${DeckUnit(card.deck ?? {})} ${slide + 1}`
  const name = Array.from(card.text.trim().replace(/\s+/g, ' ') || 'Deck')
  const room = MAX_IMAGE_NAME - Array.from(page).length
  return (name.length <= room ? name.join('') : `${name.slice(0, room - 1).join('')}…`) + page
}

/**
 * Deck card `deckId`'s page `slide` (else the one shown) as an image card
 * sharing its stored image: centred `at` a point, else in the clear spot
 * nearest the deck's right among `taken`. Nothing for a card that is no deck
 * or a page it lacks.
 */
export function pageCard(
  doc: CanvasDoc,
  deckId: string,
  place: { slide?: number; at?: { x: number; y: number } },
  taken: readonly Box[],
  newId: () => string = () => crypto.randomUUID(),
): CanvasCard | null {
  const card = doc.cards.find((c) => c.id === deckId)
  if (!card?.deck) return null
  const slide = place.slide ?? shownSlide(card.deck)
  const page = card.deck.slides[slide]
  if (!page) return null
  const { w, h } = cardSize(page.image, true)
  const spot = place.at
    ? { x: place.at.x - w / 2, y: place.at.y - h / 2 }
    : freeSpot({ x: card.x + card.w + GAP, y: card.y, w, h }, taken, { probes: MAX_PROBES })
  const text = pageCaption(card, slide)
  const lines = page.lines && { lines: page.lines }
  return { id: newId(), kind: 'image', image: page.image, text, caption: true, ...spot, w, h, ...lines }
}
