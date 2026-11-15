import { useEffect, useLayoutEffect } from 'react'

import { markScrollEdges, watchScrollEdges, type ScrollAxis } from '@/lib/scrollEdges'

/** Marks the ends of `el` where content is cut off, for the edge blur. */
export function useScrollEdges(el: HTMLElement | null, axis: ScrollAxis): void {
  useEffect(() => (el ? watchScrollEdges(el, axis) : undefined), [el, axis])
  useLayoutEffect(() => {
    if (el) markScrollEdges(el, axis)
  })
}
