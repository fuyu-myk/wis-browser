/**
 * Snapping while a drag or resize is under way: the items on screen to line
 * up with, gathered once as it starts, and the guides that show what lined up.
 */

import { useRef, useState } from 'react'

import { frameAround, toCanvas, type Box, type CanvasCard, type CanvasDoc, type CanvasView } from '@/features/canvas/lib/canvas'
import { edgeGuides, SNAP_PX, snapMove, snapResize, type Gap, type Guide } from '@/features/canvas/lib/canvasSnap'

import type { DragBase } from '@/features/canvas/components/paintDrag'

const SVG = 'http://www.w3.org/2000/svg'
/** How far a gap's dimension line stands off the items. */
const DIM = { off: 10, tick: 4, space: 4, text: 11 }

export interface SnapHost {
  doc: () => CanvasDoc
  view: () => CanvasView
  size: () => { w: number; h: number }
  boxOf: (card: CanvasCard) => Box
}

type Size = { w: number; h: number }
type Four = readonly [number, number, number, number]
interface Shown {
  guides: readonly Guide[]
  gaps: readonly Gap[]
}
const NOTHING: Shown = { guides: [], gaps: [] }

const lineOf = (g: Guide): Four => (g.axis === 'x' ? [g.at, g.from, g.at, g.to] : [g.from, g.at, g.to, g.at])

interface Label {
  x: number
  y: number
  text: string
  beside: boolean
}

/**
 * A gap as a ticked dimension line with its size: above the items for a gap
 * across, to their right for one down.
 */
function dimensionOf(g: Gap, k: number): { lines: Four[]; label: Label } {
  const [off, tick, space] = [DIM.off / k, DIM.tick / k, DIM.space / k]
  const text = String(Math.round(g.to - g.from))
  const mid = (g.from + g.to) / 2
  if (g.axis === 'x') {
    const y = g.lo - off
    return {
      lines: [
        [g.from, y, g.to, y],
        [g.from, y - tick, g.from, y + tick],
        [g.to, y - tick, g.to, y + tick],
      ],
      label: { x: mid, y: y - space, text, beside: false },
    }
  }
  const x = g.hi + off
  return {
    lines: [
      [x, g.from, x, g.to],
      [x - tick, g.from, x + tick, g.from],
      [x - tick, g.to, x + tick, g.to],
    ],
    label: { x: x + tick + space, y: mid, text, beside: true },
  }
}

function paintLabels(group: SVGGElement, labels: readonly Label[], k: number) {
  while (group.childElementCount > labels.length) group.lastElementChild?.remove()
  while (group.childElementCount < labels.length) group.appendChild(document.createElementNS(SVG, 'text'))
  labels.forEach((label, i) => {
    const text = group.children[i]
    const set = (name: string, value: number | string) => text.setAttribute(name, String(value))
    set('x', label.x)
    set('y', label.y)
    set('font-size', DIM.text / k)
    set('text-anchor', label.beside ? 'start' : 'middle')
    set('dominant-baseline', label.beside ? 'central' : 'auto')
    text.textContent = label.text
  })
}

/** The group `svg` keeps at `index`, made on first use. */
function groupOf(svg: SVGSVGElement, index: number): SVGGElement {
  while (svg.childElementCount <= index) svg.appendChild(document.createElementNS(SVG, 'g'))
  return svg.children[index] as SVGGElement
}

const overlaps = (a: Box, b: Box) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h

/** Keeps one `tag` child of `group` per entry, its four attributes set from it. */
function paintAll(group: SVGGElement, tag: string, names: readonly string[], entries: readonly Four[]) {
  while (group.childElementCount > entries.length) group.lastElementChild?.remove()
  while (group.childElementCount < entries.length) group.appendChild(document.createElementNS(SVG, tag))
  entries.forEach((values, i) => names.forEach((name, at) => group.children[i].setAttribute(name, String(values[at]))))
}

export function useSnapGuides(host: SnapHost) {
  const latest = useRef(host)
  latest.current = host
  const layer = useRef<SVGSVGElement>(null)
  const shown = useRef<Shown>(NOTHING)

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
        shown.current = snapped ?? NOTHING
        return { dx: dx + (snapped?.dx ?? 0), dy: dy + (snapped?.dy ?? 0) }
      }
    }
    /** For a resize of `item` from its bottom right. */
    const resize = (item: Box & { id: string }, axes: { x: boolean; y: boolean }, limit: (w: number, h: number) => Size) => {
      const around = targets(new Set([item.id]))
      return (w: number, h: number, free: boolean) => {
        const snapped = free ? null : snapResize({ ...item, w, h }, around, reach(), axes)
        const size = limit(w + (snapped?.dw ?? 0), h + (snapped?.dh ?? 0))
        shown.current = free ? NOTHING : { guides: edgeGuides({ ...item, ...size }, around, axes), gaps: [] }
        return size
      }
    }
    const clear = () => {
      shown.current = NOTHING
    }
    const paint = () => {
      const svg = layer.current
      if (!svg) return
      const { guides, gaps } = shown.current
      const k = latest.current.view().k
      const dimensions = gaps.map((g) => dimensionOf(g, k))
      const ends = ['x1', 'y1', 'x2', 'y2']
      paintAll(groupOf(svg, 0), 'line', ends, dimensions.flatMap((d) => d.lines))
      paintAll(groupOf(svg, 1), 'line', ends, guides.map(lineOf))
      paintLabels(groupOf(svg, 2), dimensions.map((d) => d.label), k)
    }
    return { move, resize, clear, paint }
  })

  return { layer, ...actions }
}
