import { useRef, useState, type MutableRefObject, type RefObject } from 'react'

import { HTML_CARD_HEIGHT, type CanvasCard, type CanvasDoc } from '@/features/canvas/lib/canvas'
import { estimateHeight } from '@/features/canvas/lib/canvasAgent'

import { noteMeasurer } from '@/features/canvas/components/noteMeasure'

export interface CardHeights {
  heights: MutableRefObject<Map<string, number>>
  /** The card each height was measured for; a changed text or width measures again. */
  measuredFor: MutableRefObject<Map<string, CanvasCard>>
  /** A card's height as drawn. */
  heightOf: (card: CanvasCard) => number
  /** Watches drawn cards and re-renders when one changes height. */
  resizes: MutableRefObject<ResizeObserver | null>
  /** Gives copies the heights their originals were drawn at. */
  adopt: (from: readonly CanvasCard[], to: readonly CanvasCard[]) => void
}

const sameShape = (a: CanvasCard | undefined, b: CanvasCard) =>
  a?.text === b.text && a.w === b.w && a.shape === b.shape && a.h === b.h

export function useCardHeights(
  layerRef: RefObject<HTMLElement>,
  docRef: MutableRefObject<CanvasDoc>,
): CardHeights {
  const heights = useRef(new Map<string, number>())
  const measuredFor = useRef(new Map<string, CanvasCard>())
  const measure = useRef<ReturnType<typeof noteMeasurer> | null>(null)
  const heightOf = useRef((card: CanvasCard): number => {
    if (card.kind !== undefined || card.collapsed) return card.h ?? HTML_CARD_HEIGHT
    const height = heights.current.get(card.id)
    if (height !== undefined && sameShape(measuredFor.current.get(card.id), card)) return height
    if (!layerRef.current) return Math.max(card.h ?? 0, estimateHeight(card))
    measure.current ??= noteMeasurer()
    return measure.current(layerRef.current, card.text, card.w, card.shape, card.h)
  }).current
  const [, setLayout] = useState(0)
  const resizes = useRef<ResizeObserver | null>(null)
  if (resizes.current === null && typeof ResizeObserver !== 'undefined') {
    resizes.current = new ResizeObserver((entries) => {
      const shown = new Map(docRef.current.cards.map((c) => [c.id, c]))
      for (const entry of entries) {
        const id = (entry.target as HTMLElement).dataset.card
        if (!id) continue
        heights.current.set(id, (entry.target as HTMLElement).offsetHeight)
        const card = shown.get(id)
        if (card) measuredFor.current.set(id, card)
      }
      setLayout((n) => n + 1)
    })
  }
  const adopt = (from: readonly CanvasCard[], to: readonly CanvasCard[]) => {
    from.forEach((card, i) => {
      const height = heights.current.get(card.id)
      const copy = to[i]
      const shown = measuredFor.current.get(card.id)
      if (height === undefined || !copy || !sameShape(shown, card)) return
      heights.current.set(copy.id, height)
      measuredFor.current.set(copy.id, copy)
    })
  }
  return { heights, measuredFor, heightOf, resizes, adopt }
}
