/** Zoom to fit, and the glide that takes the view there. */

import { frameAround, MIN_ZOOM, type Box, type CanvasCard, type CanvasDoc, type CanvasView } from '@/features/canvas/lib/canvas'

type BoxOf = (card: CanvasCard) => Box
type Picked = { kind: 'edge' | 'frame'; id: string } | null

/** Screen space kept clear around what a fit shows. */
export const FIT_MARGIN = 64
const FIT_MAX_ZOOM = 1
export const GLIDE_MS = 250

/** The view that shows `box` whole and centred in a `w` by `h` viewport. */
export function viewToFit(box: Box, w: number, h: number): CanvasView {
  const roomW = Math.max(1, w - 2 * FIT_MARGIN)
  const roomH = Math.max(1, h - 2 * FIT_MARGIN)
  const fits = Math.min(roomW / Math.max(1, box.w), roomH / Math.max(1, box.h))
  const k = Math.min(FIT_MAX_ZOOM, Math.max(MIN_ZOOM, fits))
  return { x: w / 2 - (box.x + box.w / 2) * k, y: h / 2 - (box.y + box.h / 2) * k, k }
}

/** 
 * Where a glide from `from` to `to` is at `t`, from 0 to 1: the middle of the
 * view moves in a straight line while the zoom changes evenly in scale.
 */
export function viewBetween(from: CanvasView, to: CanvasView, t: number, w: number, h: number): CanvasView {
  if (t >= 1) return to
  const middle = (v: CanvasView) => ({ x: (w / 2 - v.x) / v.k, y: (h / 2 - v.y) / v.k })
  const [a, b] = [middle(from), middle(to)]
  const k = from.k * (to.k / from.k) ** t
  const x = a.x + (b.x - a.x) * t
  const y = a.y + (b.y - a.y) * t
  return { x: w / 2 - x * k, y: h / 2 - y * k, k }
}

/** Every card and frame on the canvas. */
export function contentBoxes(doc: CanvasDoc, boxOf: BoxOf): Box[] {
  return [...doc.cards.map((c) => boxOf(c)), ...doc.frames]
}

/** A picked frame, a picked arrow's two cards, else the selected cards. */
export function chosenBoxes(doc: CanvasDoc, boxOf: BoxOf, selected: ReadonlySet<string>, picked: Picked): Box[] {
  if (picked?.kind === 'frame') return doc.frames.filter((f) => f.id === picked.id)
  const edge = picked?.kind === 'edge' ? doc.edges.find((e) => e.id === picked.id) : undefined
  const ids = edge ? new Set([edge.from, edge.to]) : selected
  return doc.cards.filter((c) => ids.has(c.id)).map((c) => boxOf(c))
}

/** The view that shows all the boxes, or null for none or a hidden canvas. */
export function fitBoxes(boxes: readonly Box[], w: number, h: number): CanvasView | null {
  return boxes.length === 0 || w <= 0 || h <= 0 ? null : viewToFit(frameAround(boxes, 0), w, h)
}

export const easeOut = (t: number): number => 1 - (1 - t) ** 3
