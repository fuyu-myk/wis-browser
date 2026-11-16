import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from 'react'

import type { CanvasFind } from '@/features/canvas/hooks/useCanvasFind'
import { cx } from '@/lib/cx'
import { ChevronDownIcon, ChevronUpIcon, SearchIcon, XIcon } from '@/lib/icons'

const LEAVE_MS = 220

const keepFocus = (e: MouseEvent) => e.preventDefault()

export function CanvasFindBar({ find }: { find: CanvasFind }) {
  const field = useRef<HTMLInputElement>(null)
  const [leaving, setLeaving] = useState(false)
  const [wasOpen, setWasOpen] = useState(find.open)
  if (wasOpen !== find.open) {
    setWasOpen(find.open)
    setLeaving(!find.open)
  }
  useEffect(() => {
    if (!leaving) return
    const timer = window.setTimeout(() => setLeaving(false), LEAVE_MS)
    return () => window.clearTimeout(timer)
  }, [leaving])
  useEffect(() => {
    field.current?.focus()
    field.current?.select()
  }, [find.summoned])
  if (!find.open && !leaving) return null

  const count = find.matches.length
  const onKey = (e: KeyboardEvent<HTMLInputElement>) => {
    const again = (e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'g'
    if (e.key === 'Escape') {
      e.preventDefault()
      e.stopPropagation()
      find.close()
    } else if (e.key === 'Enter' || again) {
      e.preventDefault()
      find.step(e.shiftKey ? -1 : 1)
    }
  }
  return (
    <div className={cx('canvas-find', { 'is-closing': leaving })} role="search" aria-label="Find on canvas">
      <SearchIcon className="canvas-find-icon" />
      <input
        ref={field}
        className="canvas-find-input"
        type="text"
        value={find.query}
        placeholder="Find on canvas"
        aria-label="Find on canvas"
        maxLength={200}
        spellCheck={false}
        onChange={(e) => find.search(e.target.value)}
        onKeyDown={onKey}
      />
      <span className="canvas-find-count" role="status">
        {leaving || find.query.trim() === '' ? '' : count === 0 ? 'No results' : `${find.current + 1} of ${count}`}
      </span>
      {find.hasHtml && (
        <label className="canvas-find-html" title="Include HTML" onMouseDown={keepFocus}>
          <input
            type="checkbox"
            aria-label="Include HTML"
            checked={find.html}
            onChange={(e) => find.includeHtml(e.target.checked)}
          />
          <span>Include HTML</span>
        </label>
      )}
      <button
        type="button"
        aria-label="Previous match"
        title="Previous (Shift+Enter)"
        disabled={count === 0}
        onMouseDown={keepFocus}
        onClick={() => find.step(-1)}
      >
        <ChevronUpIcon />
      </button>
      <button
        type="button"
        aria-label="Next match"
        title="Next (Enter)"
        disabled={count === 0}
        onMouseDown={keepFocus}
        onClick={() => find.step(1)}
      >
        <ChevronDownIcon />
      </button>
      <button type="button" aria-label="Close find" title="Close (Escape)" onClick={find.close}>
        <XIcon />
      </button>
    </div>
  )
}
