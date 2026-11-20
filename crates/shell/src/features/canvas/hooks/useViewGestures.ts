import { useEffect, useRef, type MutableRefObject, type RefObject } from 'react'

import { zoomAt, type CanvasView } from '@/features/canvas/lib/canvas'
import {
  COLUMN_SCROLLERS,
  gestureLatch,
  GRID_SCROLLERS,
  scrolledTo,
  scrollsBlock,
  SIDE_SCROLLERS,
  type SideScroll,
} from '@/features/canvas/lib/canvasWheel'

const LINE_PX = 16

/** The block a gesture scrolls, which way, with its position kept fractional. */
interface BlockScroll extends SideScroll {
  block: HTMLElement
  upright: boolean
  /** The other way, for a block that scrolls both ways in one gesture. */
  cross?: SideScroll
}

interface GestureEvent extends UIEvent {
  scale: number
  clientX: number
  clientY: number
}

export function useViewGestures(
  viewport: RefObject<HTMLElement | null>,
  view: MutableRefObject<CanvasView>,
  moved: () => void,
): void {
  const onMoved = useRef(moved)
  onMoved.current = moved

  useEffect(() => {
    const el = viewport.current
    if (!el) return
    const local = (clientX: number, clientY: number) => {
      const rect = el.getBoundingClientRect()
      return { x: clientX - rect.left, y: clientY - rect.top }
    }
    let latch = gestureLatch<BlockScroll>()
    const blockUnder = (target: EventTarget | null, dx: number, dy: number): BlockScroll | null => {
      if (!(target instanceof Element)) return null
      const side = target.closest<HTMLElement>(SIDE_SCROLLERS)
      const across = side && { left: side.scrollLeft, room: side.scrollWidth - side.clientWidth }
      if (side && across && scrollsBlock(dx, dy, across)) return { block: side, upright: false, ...across }
      const column = target.closest<HTMLElement>(COLUMN_SCROLLERS)
      const down = column && { left: column.scrollTop, room: column.scrollHeight - column.clientHeight }
      return column && down && scrollsBlock(dy, dx, down) ? { block: column, upright: true, ...down } : null
    }
    const bothWays = (picked: BlockScroll | null): BlockScroll | null => {
      if (!picked?.block.matches(GRID_SCROLLERS)) return picked
      const { block } = picked
      const cross = picked.upright
        ? { left: block.scrollLeft, room: block.scrollWidth - block.clientWidth }
        : { left: block.scrollTop, room: block.scrollHeight - block.clientHeight }
      return { ...picked, cross }
    }
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey && (e.target as Element).closest('textarea')) return
      e.preventDefault()
      const scale = e.deltaMode === 1 ? LINE_PX : 1
      const dx = e.deltaX * scale
      const dy = e.deltaY * scale
      if (e.ctrlKey) latch = gestureLatch<BlockScroll>()
      const scrolling = e.ctrlKey ? null : latch(e.timeStamp, () => bothWays(blockUnder(e.target, dx, dy)))
      if (scrolling) {
        const { block, cross, upright } = scrolling
        scrolling.left = scrolledTo(scrolling, upright ? dy : dx, view.current.k)
        if (cross) cross.left = scrolledTo(cross, upright ? dx : dy, view.current.k)
        const [top, left] = upright ? [scrolling.left, cross?.left] : [cross?.left, scrolling.left]
        if (top !== undefined) block.scrollTop = top
        if (left !== undefined) block.scrollLeft = left
        return
      }
      const p = local(e.clientX, e.clientY)
      view.current = e.ctrlKey
        ? zoomAt(view.current, p.x, p.y, Math.exp(-dy * 0.01))
        : { ...view.current, x: view.current.x - dx, y: view.current.y - dy }
      onMoved.current()
    }
    let pinch = 1
    const onGestureStart = (e: Event) => {
      e.preventDefault()
      pinch = 1
    }
    const onGestureChange = (e: Event) => {
      e.preventDefault()
      const g = e as GestureEvent
      const p = local(g.clientX, g.clientY)
      view.current = zoomAt(view.current, p.x, p.y, g.scale / pinch)
      pinch = g.scale
      onMoved.current()
    }
    el.addEventListener('wheel', onWheel, { passive: false })
    el.addEventListener('gesturestart', onGestureStart)
    el.addEventListener('gesturechange', onGestureChange)
    return () => {
      el.removeEventListener('wheel', onWheel)
      el.removeEventListener('gesturestart', onGestureStart)
      el.removeEventListener('gesturechange', onGestureChange)
    }
  }, [viewport, view])
}
