/**
 * Where the canvas looks and how far in: painted once per frame straight into
 * the layer's transform, and kept once still.
 */

import { useEffect, useRef, useState, type MutableRefObject, type RefObject } from 'react'

import { zoomAt, type Box, type CanvasView } from '@/features/canvas/lib/canvas'
import { easeOut, FIT_MARGIN, fitBoxes, GLIDE_MS, viewBetween } from '@/features/canvas/lib/canvasZoom'
import { useViewGestures } from '@/features/canvas/hooks/useViewGestures'

const VIEW_SETTLE_MS = 400
/** Below this zoom cards stop drawing their content. */
export const FAR_ZOOM = 0.35

export const viewTransform = ({ x, y, k }: CanvasView) => `translate3d(${x}px,${y}px,0) scale(${k})`

export interface SurfaceView {
  view: MutableRefObject<CanvasView>
  /** The zoom the view last settled at. */
  zoom: number
  /** Paints on the next frame. */
  schedule: () => void
  settle: () => void
  zoomBy: (factor: number) => void
  /** Glides to show the boxes, or jumps there under Reduce Motion; a press or any other move stops it. */
  fitTo: (boxes: readonly Box[]) => void
  /** Glides just far enough, at the same zoom, to bring the box into view. */
  reveal: (box: Box) => void
  size: () => { w: number; h: number }
}

/** `paintMore` paints whatever else moves with the view in the same frame. */
export function useSurfaceView(
  viewport: RefObject<HTMLElement>,
  layer: RefObject<HTMLElement>,
  label: RefObject<HTMLElement>,
  start: CanvasView,
  onView: (view: CanvasView) => void,
  paintMore: () => void,
): SurfaceView {
  const view = useRef(start)
  const frame = useRef(0)
  const timer = useRef(0)
  const [zoom, setZoom] = useState(start.k)
  const latest = useRef({ onView, paintMore })
  latest.current = { onView, paintMore }

  const [actions] = useState(() => {
    let gliding = 0
    const paint = () => {
      frame.current = 0
      const { k } = view.current
      if (layer.current) {
        layer.current.style.transform = viewTransform(view.current)
        layer.current.classList.toggle('is-far', k < FAR_ZOOM)
      }
      if (label.current) label.current.textContent = `${Math.round(k * 100)}%`
      latest.current.paintMore()
    }
    const halt = () => {
      cancelAnimationFrame(gliding)
      const was = gliding !== 0
      gliding = 0
      return was
    }
    const schedule = () => {
      if (halt()) settle()
      if (frame.current === 0) frame.current = requestAnimationFrame(paint)
    }
    const settle = () => {
      window.clearTimeout(timer.current)
      timer.current = window.setTimeout(() => {
        latest.current.onView(view.current)
        setZoom(view.current.k)
      }, VIEW_SETTLE_MS)
    }
    const size = () => {
      const rect = viewport.current?.getBoundingClientRect()
      return { w: rect?.width ?? 0, h: rect?.height ?? 0 }
    }
    const zoomBy = (factor: number) => {
      const { w, h } = size()
      view.current = zoomAt(view.current, w / 2, h / 2, factor)
      schedule()
      settle()
    }
    const glideTo = (to: CanvasView) => {
      const { w, h } = size()
      const from = view.current
      schedule()
      settle()
      if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
        view.current = to
        settle()
        return
      }
      const start = performance.now()
      const step = (now: number) => {
        const t = Math.min(1, (now - start) / GLIDE_MS)
        view.current = viewBetween(from, to, easeOut(t), w, h)
        paint()
        gliding = t < 1 ? requestAnimationFrame(step) : 0
        if (gliding === 0) settle()
      }
      gliding = requestAnimationFrame(step)
    }
    const fitTo = (boxes: readonly Box[]) => {
      const { w, h } = size()
      const to = fitBoxes(boxes, w, h)
      if (to) glideTo(to)
    }
    const reveal = (box: Box) => {
      const { w, h } = size()
      const v = view.current
      const into = (at: number, span: number, room: number) =>
        at < FIT_MARGIN ? FIT_MARGIN - at : at + span > room - FIT_MARGIN ? room - FIT_MARGIN - at - span : 0
      const dx = into(box.x * v.k + v.x, box.w * v.k, w)
      const dy = into(box.y * v.k + v.y, box.h * v.k, h)
      if (dx !== 0 || dy !== 0) glideTo({ ...v, x: v.x + dx, y: v.y + dy })
    }
    return { schedule, settle, zoomBy, fitTo, reveal, size, halt }
  })

  useViewGestures(viewport, view, () => {
    actions.schedule()
    actions.settle()
  })
  useEffect(() => {
    const el = viewport.current
    const press = () => {
      if (actions.halt()) actions.settle()
    }
    el?.addEventListener('pointerdown', press, true)
    actions.schedule()
    return () => {
      el?.removeEventListener('pointerdown', press, true)
      window.clearTimeout(timer.current)
      cancelAnimationFrame(frame.current)
      actions.halt()
    }
  }, [actions, viewport])

  return { view, zoom, ...actions }
}
