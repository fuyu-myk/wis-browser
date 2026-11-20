import { Fragment, useEffect, useLayoutEffect, useRef } from 'react'

import type { MenuItem } from '@/features/canvas/lib/canvasMenu'
import { cx } from '@/lib/cx'

interface CanvasMenuProps {
  x: number
  y: number
  items: readonly MenuItem[]
  onClose: () => void
}

const EDGE_GAP = 8

export function CanvasMenu({ x, y, items, onClose }: CanvasMenuProps) {
  const ref = useRef<HTMLDivElement>(null)

  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const { width, height } = el.getBoundingClientRect()
    el.style.left = `${Math.max(EDGE_GAP, Math.min(x, window.innerWidth - width - EDGE_GAP))}px`
    el.style.top = `${Math.max(EDGE_GAP, Math.min(y, window.innerHeight - height - EDGE_GAP))}px`
  }, [x, y])

  useEffect(() => {
    const onDown = (e: PointerEvent) => {
      if (!ref.current?.contains(e.target as Node)) onClose()
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      e.stopPropagation()
      onClose()
    }
    window.addEventListener('pointerdown', onDown, true)
    window.addEventListener('keydown', onKey, true)
    window.addEventListener('wheel', onClose, true)
    window.addEventListener('blur', onClose)
    return () => {
      window.removeEventListener('pointerdown', onDown, true)
      window.removeEventListener('keydown', onKey, true)
      window.removeEventListener('wheel', onClose, true)
      window.removeEventListener('blur', onClose)
    }
  }, [onClose])

  return (
    <div
      ref={ref}
      className="canvas-menu canvas-context-menu"
      role="menu"
      style={{ left: x, top: y }}
      onContextMenu={(e) => e.preventDefault()}
    >
      {items.map((item) => (
        <Fragment key={item.label}>
          {item.divided && <hr />}
          <button
            type="button"
            role={item.checked === undefined ? 'menuitem' : 'menuitemcheckbox'}
            aria-checked={item.checked}
            className={cx({ 'is-danger': item.danger })}
            disabled={item.disabled}
            aria-keyshortcuts={item.keys}
            onClick={() => {
              onClose()
              item.run()
            }}
          >
            {item.label}
            {item.shortcut && <kbd>{item.shortcut}</kbd>}
            {item.checked && (
              <svg className="canvas-menu-tick" viewBox="0 0 16 16" aria-hidden>
                <path d="M3.5 8.5l3 3 6-7" />
              </svg>
            )}
          </button>
        </Fragment>
      ))}
    </div>
  )
}
