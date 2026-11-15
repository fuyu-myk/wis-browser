import { useEffect, useRef, type RefObject } from 'react'

type Point = { x: number; y: number }

/** Where the pointer last was over the canvas, null once it leaves. */
export function useViewportPointer(viewport: RefObject<HTMLElement>): RefObject<Point | null> {
  const pointer = useRef<Point | null>(null)
  useEffect(() => {
    const el = viewport.current
    if (!el) return
    const move = (e: PointerEvent) => {
      pointer.current = { x: e.clientX, y: e.clientY }
    }
    const leave = () => {
      pointer.current = null
    }
    el.addEventListener('pointermove', move, { passive: true })
    el.addEventListener('pointerleave', leave)
    return () => {
      el.removeEventListener('pointermove', move)
      el.removeEventListener('pointerleave', leave)
    }
  }, [viewport])
  return pointer
}

/** Where something pasted lands: under the pointer, else mid-view. */
export function pasteSpot(el: HTMLElement, pointer: Point | null): Point {
  if (pointer) return pointer
  const rect = el.getBoundingClientRect()
  return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 }
}
