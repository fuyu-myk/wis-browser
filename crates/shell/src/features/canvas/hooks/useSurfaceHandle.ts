import { useEffect, useLayoutEffect, useRef, type MutableRefObject } from 'react'

import { toCanvas, type CanvasCard, type CanvasView } from '@/features/canvas/lib/canvas'
import type { SurfaceHandle } from '@/features/canvas/components/CanvasSurface'

/** Fills in the surface's handle for the canvas app: the selection, the part of the canvas in view, card heights, and selecting. */
export function useSurfaceHandle(
  handle: MutableRefObject<SurfaceHandle | null> | undefined,
  selected: MutableRefObject<ReadonlySet<string>>,
  view: MutableRefObject<CanvasView>,
  heightOf: (card: CanvasCard) => number,
  select: (ids: readonly string[]) => void,
) {
  const choose = useRef(select)
  useLayoutEffect(() => {
    choose.current = select
  })
  useEffect(() => {
    if (!handle) return
    handle.current = {
      selection: () => [...selected.current],
      view: () => {
        const a = toCanvas(view.current, 0, 0)
        const b = toCanvas(view.current, window.innerWidth, window.innerHeight)
        return { x: a.x, y: a.y, w: b.x - a.x, h: b.y - a.y }
      },
      heightOf,
      select: (ids) => choose.current(ids),
    }
    return () => {
      handle.current = null
    }
  }, [handle, heightOf, view, selected])
}
