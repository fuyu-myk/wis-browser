/**
 * Dragging empty canvas draws a box that selects the cards it touches, with
 * their groups unless Cmd is held; Shift adds to the selection.
 */

import { useRef, useState, type PointerEvent as ReactPointerEvent } from 'react'

import { boxBetween, cardsTouching, expandToGroups, toCanvas, type Box, type CanvasDoc, type CanvasView } from '@/features/canvas/lib/canvas'

import { follow } from '@/features/canvas/components/dom'

type Point = { x: number; y: number }

export interface BoxSelectHost {
  doc: () => CanvasDoc
  view: () => CanvasView
  local: (clientX: number, clientY: number) => Point
  heightOf: (id: string) => number
  selected: () => ReadonlySet<string>
  select: (ids: ReadonlySet<string>) => void
}

export function useBoxSelect(host: BoxSelectHost): { marquee: Box | null; start: (e: ReactPointerEvent<HTMLElement>) => void } {
  const latest = useRef(host)
  latest.current = host
  const [marquee, setMarquee] = useState<Box | null>(null)

  const start = (e: ReactPointerEvent<HTMLElement>) => {
    const { doc, view, local, heightOf, selected, select } = latest.current
    const keep = e.shiftKey ? selected() : new Set<string>()
    const deep = e.metaKey
    const from = local(e.clientX, e.clientY)
    const boxes = doc().cards.map((c) => ({ id: c.id, x: c.x, y: c.y, w: c.w, h: heightOf(c.id) }))
    select(keep)
    let to = from
    let pending = 0
    const update = () => {
      pending = 0
      const box = boxBetween(from.x, from.y, to.x, to.y)
      setMarquee(box)
      const a = toCanvas(view(), box.x, box.y)
      const b = toCanvas(view(), box.x + box.w, box.y + box.h)
      const picked = new Set([...keep, ...cardsTouching(boxes, boxBetween(a.x, a.y, b.x, b.y))])
      select(deep ? picked : expandToGroups(doc(), picked))
    }
    follow(
      (ev) => {
        to = local(ev.clientX, ev.clientY)
        if (pending === 0) pending = requestAnimationFrame(update)
      },
      () => {
        cancelAnimationFrame(pending)
        setMarquee(null)
      },
    )
  }

  return { marquee, start }
}
