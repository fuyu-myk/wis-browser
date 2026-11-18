import { useLayoutEffect, useState, type CSSProperties, type RefObject } from 'react'

import { motionStill } from '@/lib/motion'
import { sidebarSpan } from '@/features/workspaces/lib/placement'

const PLACE_FALLBACK_MS = 320
const STILL_PLACE_MS = 32
const MARGIN = 8

/**
 * Places a popover under `anchor`, kept inside the sidebar it sits in, `width`
 * wide or as wide as the sidebar (`'fill'`). A collapsed sidebar expands as
 * the popover opens, so `placed` waits for that width transition before the
 * popover shows.
 */
export function useSidebarPlacement(
  open: boolean,
  anchor: RefObject<HTMLElement | null>,
  width: number | 'fill',
): { style: CSSProperties; placed: boolean } {
  const [style, setStyle] = useState<CSSProperties>({})
  const [placed, setPlaced] = useState(false)

  useLayoutEffect(() => {
    if (!open) {
      setPlaced(false)
      return
    }

    const initialSidebar = anchor.current?.closest('.kb-side') as HTMLElement | null
    const startsCollapsed = !!initialSidebar && !initialSidebar.classList.contains('is-expanded')
    const place = () => {
      const el = anchor.current
      if (!el) return
      const rect = el.getBoundingClientRect()
      const bounds = (el.closest('.kb-side') as HTMLElement | null)?.getBoundingClientRect()
      const side = { left: bounds?.left ?? 0, right: bounds?.right ?? window.innerWidth }
      setStyle({ top: rect.bottom + 6, ...sidebarSpan(rect.left, side, width, MARGIN) })
    }
    place()

    if (!startsCollapsed) setPlaced(true)
    const settle = () => {
      place()
      setPlaced(true)
    }
    const fallback = startsCollapsed
      ? window.setTimeout(settle, motionStill() ? STILL_PLACE_MS : PLACE_FALLBACK_MS)
      : 0
    window.addEventListener('resize', place)
    window.addEventListener('scroll', place, true)

    const el = anchor.current
    const sidebar = el?.closest('.kb-side') as HTMLElement | null
    const observer = el ? new ResizeObserver(place) : null
    if (el && observer) observer.observe(el)
    const onTransitionEnd = (e: TransitionEvent) => {
      place()
      if (e.propertyName === 'width') setPlaced(true)
    }
    if (sidebar) {
      sidebar.addEventListener('transitionrun', place)
      sidebar.addEventListener('transitionend', onTransitionEnd)
    }
    return () => {
      window.clearTimeout(fallback)
      window.removeEventListener('resize', place)
      window.removeEventListener('scroll', place, true)
      observer?.disconnect()
      if (sidebar) {
        sidebar.removeEventListener('transitionrun', place)
        sidebar.removeEventListener('transitionend', onTransitionEnd)
      }
    }
  }, [open, anchor, width])

  return { style, placed }
}
