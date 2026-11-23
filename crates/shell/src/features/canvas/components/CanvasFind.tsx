import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from 'react'

import type { CanvasFind } from '@/features/canvas/hooks/useCanvasFind'
import { cx } from '@/lib/cx'
import { ChevronDownIcon, ChevronUpIcon, SearchIcon, XIcon } from '@/lib/icons'

const LEAVE_MS = 220

const keepFocus = (e: MouseEvent) => e.preventDefault()
const counted = (n: number) => n.toLocaleString('en-GB')

function countText(find: CanvasFind): string {
  const hidden = find.hidden > 0 ? ` · ${counted(find.hidden)} hidden by filters` : ''
  if (find.count === 0) return `No results${hidden}`
  return `${counted(find.current + 1)} of ${counted(find.count)}${find.more ? '+' : ''}${hidden}`
}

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

  const count = find.count
  const label = find.scope ? `Find in ${find.scope.name}` : 'Find on canvas'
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
    <div
      className={cx('canvas-find', { 'is-closing': leaving, 'is-scoped': find.scope !== null })}
      role="search"
      aria-label={label}
    >
      <SearchIcon className="canvas-find-icon" />
      {find.scope && (
        <span className="canvas-find-scope" title={find.scope.name}>
          <span className="canvas-find-scope-name">In {find.scope.name}</span>
          <button
            type="button"
            aria-label="Find in the whole canvas"
            title="Find in the whole canvas"
            onMouseDown={keepFocus}
            onClick={find.widen}
          >
            <XIcon />
          </button>
        </span>
      )}
      <input
        ref={field}
        className="canvas-find-input"
        type="text"
        value={find.query}
        placeholder={find.scope ? `Find in this ${find.scope.noun}` : 'Find in canvas'}
        aria-label={label}
        maxLength={200}
        spellCheck={false}
        onChange={(e) => find.search(e.target.value)}
        onKeyDown={onKey}
      />
      <span className="canvas-find-count" role="status">
        {leaving || find.query.trim() === '' ? '' : countText(find)}
      </span>
      {find.hasHtml && !find.scope && (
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
