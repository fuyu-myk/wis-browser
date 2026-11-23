import type { CanvasDoc } from '@/features/canvas/lib/canvas'
import { deckStep } from '@/features/canvas/lib/canvasDeck'
import type { Way } from '@/features/canvas/lib/canvasMindMap'
import { shownSheet, widthsOf } from '@/features/canvas/lib/canvasTable'
import { keyScroll, type TableKey } from '@/features/canvas/lib/tableScroll'

export type PageKey = Exclude<TableKey, Way>

interface CardKeyHost {
  doc: { readonly current: CanvasDoc }
  els: ReadonlyMap<string, HTMLElement>
  fit: (grow: (doc: CanvasDoc) => CanvasDoc) => void
  /** Moves from a card to the next one along `way`. */
  move: (id: string, way: Way) => void
}

/**
 * The arrow and page keys on the one card selected: a deck turns its page, a table scrolls, and past
 * either end, or on any other card, the arrows move on to the next card.
 */
export function cardKeys({ doc, els, fit, move }: CardKeyHost) {
  const scroll = (id: string, key: TableKey): { table: boolean; moved: boolean } => {
    const card = doc.current.cards.find((c) => c.id === id)
    if (!card?.table || card.collapsed !== undefined) return { table: false, moved: false }
    const body = els.get(id)?.querySelector<HTMLElement>('.canvas-table-body')
    if (!body) return { table: true, moved: false }
    const to = keyScroll(widthsOf(card.table.sheets[shownSheet(card.table)]), body, key)
    const still = Math.abs(to.top - body.scrollTop) < 1 && Math.abs(to.left - body.scrollLeft) < 1
    if (still) return { table: true, moved: false }
    body.scrollTo(to)
    return { table: true, moved: true }
  }
  return {
    step(id: string, way: Way) {
      const flipped = deckStep(doc.current, id, way)
      if (flipped) fit(() => flipped)
      else if (!scroll(id, way).moved) move(id, way)
    },
    page: (id: string, key: PageKey): boolean => scroll(id, key).table,
  }
}
