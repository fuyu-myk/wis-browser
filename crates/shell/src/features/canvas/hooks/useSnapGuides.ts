/**
 * Snapping while a drag or resize is under way: the items on screen to line
 * up with, gathered once as it starts, and the guides that show what lined up.
 */

import { useRef, useState } from 'react'

import { frameAround, toCanvas, type Box, type CanvasCard, type CanvasDoc, type CanvasView } from '@/features/canvas/lib/canvas'
import { edgeGuides, SNAP_PX, snapMove, snapResize, type Guide } from '@/features/canvas/lib/canvasSnap'

import type { DragBase } from '@/features/canvas/components/paintDrag'

const SVG = 'http://www.w3.org/2000/svg'

export interface SnapHost {
  doc: () => CanvasDoc
  view: () => CanvasView
  size: () => { w: number; h: number }
  boxOf: (card: CanvasCard) => Box
}

type Size = { w: number; h: number }

const overlaps = (a: Box, b: Box) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h

function paintGuides(svg: SVGSVGElement | null, guides: readonly Guide[]) {
  if (!svg) return
  while (svg.childElementCount > guides.length) svg.lastElementChild?.remove()
  while (svg.childElementCount < guides.length) svg.appendChild(document.createElementNS(SVG, 'line'))
  guides.forEach((g, i) => {
    const ends = g.axis === 'x' ? [g.at, g.from, g.at, g.to] : [g.from, g.at, g.to, g.at]
    const line = svg.children[i]
    ;['x1', 'y1', 'x2', 'y2'].forEach((name, at) => line.setAttribute(name, String(ends[at])))
  })
}

export function useSnapGuides(host: SnapHost) {
  const latest = useRef(host)
  latest.current = host
  const layer = useRef<SVGSVGElement>(null)
  const guides = useRef<Guide[]>([])

  const [actions] = useState(() => {
    const reach = () => SNAP_PX / latest.current.view().k
    const targets = (skip: ReadonlySet<string>): Box[] => {
      const { doc, view, size, boxOf } = latest.current
      const { w, h } = size()
      const a = toCanvas(view(), 0, 0)
      const b = toCanvas(view(), w, h)
      const seen = { x: a.x, y: a.y, w: b.x - a.x, h: b.y - a.y }
      const { cards, frames } = doc()
      const boxes = [...cards.filter((c) => !skip.has(c.id)).map((c) => boxOf(c)), ...frames.filter((f) => !skip.has(f.id))]
      return boxes.filter((box) => overlaps(box, seen))
    }
    /** For a drag of `base`: where a pointer moved by (dx, dy) takes it. */
    const move = (base: DragBase) => {
      const own = [...[...base.bases.values()].map((c) => latest.current.boxOf(c)), ...base.frames.values()]
      const from = frameAround(own, 0)
      const around = targets(new Set([...base.bases.keys(), ...base.frames.keys()]))
      return (dx: number, dy: number, free: boolean) => {
        const snapped = free ? null : snapMove({ ...from, x: from.x + dx, y: from.y + dy }, around, reach())
        guides.current = snapped?.guides ?? []
        return { dx: dx + (snapped?.dx ?? 0), dy: dy + (snapped?.dy ?? 0) }
      }
    }
    /** For a resize of `item` from its bottom right. */
    const resize = (item: Box & { id: string }, axes: { x: boolean; y: boolean }, limit: (w: number, h: number) => Size) => {
      const around = targets(new Set([item.id]))
      return (w: number, h: number, free: boolean) => {
        const snapped = free ? null : snapResize({ ...item, w, h }, around, reach(), axes)
        const size = limit(w + (snapped?.dw ?? 0), h + (snapped?.dh ?? 0))
        guides.current = free ? [] : edgeGuides({ ...item, ...size }, around, axes)
        return size
      }
    }
    const clear = () => {
      guides.current = []
    }
    const paint = () => paintGuides(layer.current, guides.current)
    return { move, resize, clear, paint }
  })

  return { layer, ...actions }
}
