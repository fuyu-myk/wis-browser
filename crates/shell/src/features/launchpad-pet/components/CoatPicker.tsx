import { useEffect, useRef, type KeyboardEvent } from 'react'

import { cx } from '@/lib/cx'
import { coatsOf, type Animal, type Coat } from '@/features/launchpad-pet/lib/coats'
import { previewOf } from '@/features/launchpad-pet/lib/frames'
import { paintFrame } from '@/features/launchpad-pet/lib/paint'

const PREVIEW_CELL = 2.5

interface CoatPickerProps {
  animal: Animal
  value: string
  onChange: (coatId: string) => void
}

/** Every coat of an animal, each drawn sitting. Loaded on demand with the rest of the drawing code. */
export default function CoatPicker({ animal, value, onChange }: CoatPickerProps) {
  const coats = coatsOf(animal)
  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const forward = e.key === 'ArrowRight' || e.key === 'ArrowDown', back = e.key === 'ArrowLeft' || e.key === 'ArrowUp'
    const at = Math.max(0, coats.findIndex((c) => c.id === value))
    const to = e.key === 'Home' ? 0 : e.key === 'End' ? coats.length - 1 : forward ? at + 1 : back ? at - 1 : null
    if (to === null) return
    e.preventDefault()
    const next = coats[(to + coats.length) % coats.length]
    onChange(next.id)
    e.currentTarget.querySelector<HTMLElement>(`[data-coat="${CSS.escape(next.id)}"]`)?.focus()
  }
  return (
    <div role="radiogroup" aria-label="Coat" className="kb-pet-coats" onKeyDown={onKey}>
      {coats.map((c) => (
        <CoatTile key={c.id} coat={c} on={c.id === value} onPick={() => onChange(c.id)} />
      ))}
    </div>
  )
}

function CoatTile({ coat, on, onPick }: { coat: Coat; on: boolean; onPick: () => void }) {
  const ref = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    const canvas = ref.current, g = canvas?.getContext('2d')
    if (!canvas || !g) return
    const frame = previewOf(coat), dpr = Math.min(2, window.devicePixelRatio || 1)
    const w = (frame[0]?.length ?? 0) * PREVIEW_CELL, h = frame.length * PREVIEW_CELL
    canvas.width = Math.round(w * dpr)
    canvas.height = Math.round(h * dpr)
    canvas.style.width = `${w}px`
    canvas.style.height = `${h}px`
    g.setTransform(dpr, 0, 0, dpr, 0, 0)
    paintFrame(g, coat, frame, 0, 0, false, { cell: PREVIEW_CELL, outline: document.body.dataset.mode === 'light' })
  }, [coat])
  return (
    <button
      type="button"
      role="radio"
      aria-checked={on}
      tabIndex={on ? 0 : -1}
      data-coat={coat.id}
      className={cx('kb-pet-coat', { on })}
      onClick={onPick}
    >
      <canvas ref={ref} aria-hidden="true" />
      <span>{coat.name}</span>
    </button>
  )
}
