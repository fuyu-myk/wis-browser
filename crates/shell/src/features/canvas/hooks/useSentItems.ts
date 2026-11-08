/**
 * Items sent to a canvas from pages become cards: those waiting in its
 * document when it opens, and those handed over while it shows. An item for
 * the canvas still loading waits for it; one for any other is kept there.
 */

import { useCallback, useEffect, useRef, type MutableRefObject } from 'react'

import { toCanvas, type CanvasCard, type CanvasDoc } from '@/features/canvas/lib/canvas'
import { estimateHeight } from '@/features/canvas/lib/canvasAgent'
import type { CanvasChannel } from '@/features/canvas/lib/canvasChannel'
import { addCards } from '@/features/canvas/lib/canvasImages'
import { routeSent, sentCards, type SentItem } from '@/features/canvas/lib/canvasSent'

import type { SurfaceHandle } from '@/features/canvas/components/CanvasSurface'

/** What a freshly loaded document had waiting. */
export interface Arrived {
  canvas: string
  items: SentItem[]
}

export function useSentItems(
  channel: CanvasChannel,
  shown: string | null,
  shownDoc: CanvasDoc | null,
  docRef: MutableRefObject<CanvasDoc | null>,
  onChange: (doc: CanvasDoc) => void,
  surface: MutableRefObject<SurfaceHandle | null>,
  arrived: MutableRefObject<Arrived | null>,
) {
  const early = useRef(new Map<string, SentItem[]>())
  const shownRef = useRef(shown)
  shownRef.current = shown

  const place = useCallback(
    (items: readonly SentItem[]) => {
      const doc = docRef.current
      if (!doc || items.length === 0) return
      const view = surface.current?.view()
      const at = view
        ? { x: view.x + view.w / 2, y: view.y + view.h / 2 }
        : toCanvas(doc.view, window.innerWidth / 2, window.innerHeight / 2)
      const height = (card: CanvasCard) => surface.current?.heightOf(card) ?? estimateHeight(card)
      const taken = doc.cards.map((card) => ({ x: card.x, y: card.y, w: card.w, h: height(card) }))
      const cards = sentCards(items, at, taken)
      onChange(addCards(doc, cards))
      surface.current?.select(cards.map((card) => card.id))
    },
    [docRef, onChange, surface],
  )

  /** Items held for canvases no longer loading go back to be kept there. */
  const release = useCallback(
    (except: string | null) => {
      for (const [canvas, items] of early.current) {
        if (canvas === except) continue
        early.current.delete(canvas)
        for (const item of items) void channel.keep(canvas, item).catch(() => undefined)
      }
    },
    [channel],
  )

  // Also on a reload of the canvas shown, whose document is new.
  useEffect(() => {
    const due = arrived.current
    if (shown === null || due?.canvas !== shown) return
    arrived.current = null
    const held = early.current.get(shown) ?? []
    early.current.delete(shown)
    release(null)
    place([...due.items, ...held])
  }, [shown, shownDoc, arrived, place, release])

  useEffect(() => {
    const stopSent = channel.onSent((canvas, item) => {
      const where = routeSent(canvas, shownRef.current, channel.loading())
      if (where === 'place') place([item])
      else if (where === 'hold') early.current.set(canvas, [...(early.current.get(canvas) ?? []), item])
      else void channel.keep(canvas, item).catch(() => undefined)
      release(channel.loading())
    })
    const stopFailed = channel.onLoadFailed(() => release(null))
    return () => {
      stopSent()
      stopFailed()
    }
  }, [channel, place, release])
}
