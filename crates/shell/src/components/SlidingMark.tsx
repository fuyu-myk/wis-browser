import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react'
import { flushSync } from 'react-dom'

import { cx } from '@/lib/cx'
import { NO_MARK, nextMark, type MarkBox } from '@/lib/slidingMark'

interface SlidingMarkProps {
  /** The strip the mark sits in. It must be its items' offset parent. */
  strip: RefObject<HTMLElement | null>
  /** Finds the selected item within the strip; `null` when nothing is selected. */
  selector: string | null
  /** Changes when items move while the selection stays (reorder, regroup). */
  layoutKey?: string
}

const boxOf = (item: HTMLElement): MarkBox => ({
  x: item.offsetLeft,
  y: item.offsetTop,
  width: item.offsetWidth,
  height: item.offsetHeight,
})

/** The shared selection highlight; rendered first inside the strip. */
export function SlidingMark({ strip, selector, layoutKey }: SlidingMarkProps) {
  const [mark, setMark] = useState(NO_MARK)
  const shownFor = useRef<string | null>(null)
  const self = useRef<HTMLSpanElement | null>(null)

  const measure = useCallback(
    (selectionMoved: boolean) => {
      const item = selector ? strip.current?.querySelector<HTMLElement>(selector) : null
      setMark((prev) => nextMark(prev, item ? boxOf(item) : null, selectionMoved))
    },
    [strip, selector],
  )

  useLayoutEffect(() => {
    const moved = shownFor.current !== selector
    shownFor.current = selector
    measure(moved)
  }, [measure, selector, layoutKey])

  useEffect(() => {
    const el = strip.current
    if (!el) return
    const ro = new ResizeObserver(() => flushSync(() => measure(false)))
    ro.observe(el)
    for (const child of el.children) if (child !== self.current) ro.observe(child)
    return () => ro.disconnect()
  }, [strip, measure, layoutKey])

  const { box } = mark
  return (
    <span
      ref={self}
      className={cx('kb-slide-mark', { 'is-shown': mark.shown, 'is-gliding': mark.glide })}
      style={
        box
          ? {
              transform: `translate(${box.x}px, ${box.y}px)`,
              width: box.width,
              height: box.height,
            }
          : undefined
      }
      aria-hidden
    />
  )
}
