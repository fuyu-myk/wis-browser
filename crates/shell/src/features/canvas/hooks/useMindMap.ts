/**
 * New cards from the keyboard. A double-click or a mind-map key opens a
 * draft, which becomes a card, joined to its parent, once it has text; Tab
 * opens a child of a card, Enter or Cmd+Enter a sibling. The arrow keys move
 * the selection along the map.
 */

import { useRef, useState } from 'react'

import { CARD_WIDTH, removeCard, updateCard, type Box, type CanvasCard, type CanvasDoc } from '@/features/canvas/lib/canvas'
import { childSpot, parentOf, siblingSpot, stepTo, withMindCard, type Next, type Way } from '@/features/canvas/lib/canvasMindMap'

export interface Draft {
  card: CanvasCard
  parent: string | null
}

export interface MindHost {
  doc: () => CanvasDoc
  change: (doc: CanvasDoc) => void
  select: (ids: ReadonlySet<string>) => void
  heightOf: (card: CanvasCard) => number
  /** Brings a spot into view. */
  reveal: (box: Box) => void
}

export function useMindMap(host: MindHost) {
  const latest = useRef(host)
  latest.current = host
  const [draft, setDraft] = useState<Draft | null>(null)

  const openFrom = (doc: CanvasDoc, from: string, way: Next) => {
    const { heightOf, reveal } = latest.current
    const at = way === 'child' ? childSpot(doc, from, heightOf) : siblingSpot(doc, from, heightOf)
    const card = { id: crypto.randomUUID(), x: at.x, y: at.y, w: CARD_WIDTH, text: '' }
    latest.current.select(new Set())
    setDraft({ card, parent: way === 'child' ? from : parentOf(doc, from) })
    reveal({ x: card.x, y: card.y, w: card.w, h: 48 })
  }

  return {
    draft,
    open: (card: CanvasCard) => setDraft({ card, parent: null }),
    /** Tab or Enter on a selected card. */
    branch: (from: string, way: Next) => openFrom(latest.current.doc(), from, way),
    /** An arrow key on a selected card. */
    step(from: string, way: Way) {
      const { doc, select, heightOf, reveal } = latest.current
      const current = doc()
      const id = stepTo(current, from, way, heightOf)
      const card = current.cards.find((c) => c.id === id)
      if (!card) return
      select(new Set([card.id]))
      reveal({ x: card.x, y: card.y, w: card.w, h: heightOf(card) })
    },
    /** The draft's text is in; `then` opens the next card from it. */
    commit(text: string, then?: Next) {
      const current = draft
      setDraft(null)
      if (!current || text.trim() === '') return
      const { doc, change, select } = latest.current
      const next = withMindCard(doc(), { ...current.card, text }, current.parent)
      change(next)
      if (then) openFrom(next, current.card.id, then)
      else select(new Set([current.card.id]))
    },
    /** Keep card's text, then open the next card. */
    finish(id: string, text: string, then: Next) {
      const { doc, change } = latest.current
      const before = doc()
      const card = before.cards.find((c) => c.id === id)
      if (!card) return
      if (text.trim() === '') return change(removeCard(before, id))
      const next = text === card.text ? before : updateCard(before, id, { text })
      if (next !== before) change(next)
      openFrom(next, id, then)
    },
  }
}
