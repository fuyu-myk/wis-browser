import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type FocusEvent,
  type MouseEvent,
  type RefObject,
} from 'react'

import { HIDDEN, nextReveal, type RevealEvent } from '@/lib/stripReveal'

const REST_MS = 300

interface StripReveal {
  shown: boolean
  barRef: RefObject<HTMLDivElement>
  stripRef: RefObject<HTMLDivElement>
  barHandlers: { onMouseEnter: () => void; onMouseLeave: () => void }
  rowHandlers: { onMouseMove: (e: MouseEvent) => void; onMouseDown: () => void; onMouseLeave: () => void }
  stripHandlers: { onFocus: () => void; onBlur: (e: FocusEvent<HTMLElement>) => void }
}

/**
 * Focus mode's folded top-tabs strip: resting on the top row's empty space or
 * focusing into the strip shows it, and leaving the bar hides it. `held` is a
 * menu or rename of the strip; a tab drag holds it too.
 */
export function useStripReveal(enabled: boolean, held: boolean): StripReveal {
  const [reveal, setReveal] = useState(HIDDEN)
  const barRef = useRef<HTMLDivElement>(null)
  const stripRef = useRef<HTMLDivElement>(null)
  const heldRef = useRef(held)
  heldRef.current = held
  const restRef = useRef<number | null>(null)

  const send = useCallback((event: RevealEvent) => {
    const holding = heldRef.current || document.body.classList.contains('is-tab-dragging')
    setReveal((r) => nextReveal(r, event, holding))
  }, [])

  const disarm = useCallback(() => {
    if (restRef.current === null) return
    window.clearTimeout(restRef.current)
    restRef.current = null
  }, [])

  useEffect(() => disarm, [disarm])

  useEffect(() => {
    if (enabled) return
    disarm()
    setReveal(HIDDEN)
  }, [enabled, disarm])

  useEffect(() => {
    if (!held) send('release')
  }, [held, send])

  useEffect(() => {
    if (!reveal.shown) return
    const onDown = (e: PointerEvent) => {
      if (!barRef.current?.contains(e.target as Node | null)) send('dismiss')
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') send('dismiss')
    }
    const onBlur = () => send('dismiss')
    const onUp = () => requestAnimationFrame(() => send('release'))
    document.addEventListener('pointerdown', onDown)
    document.addEventListener('keydown', onKey)
    document.addEventListener('pointerup', onUp)
    window.addEventListener('blur', onBlur)
    return () => {
      document.removeEventListener('pointerdown', onDown)
      document.removeEventListener('keydown', onKey)
      document.removeEventListener('pointerup', onUp)
      window.removeEventListener('blur', onBlur)
    }
  }, [reveal.shown, send])

  useEffect(() => {
    const active = document.activeElement
    if (!reveal.shown && active instanceof HTMLElement && stripRef.current?.contains(active)) active.blur()
  }, [reveal.shown])

  const onMouseMove = (e: MouseEvent) => {
    if (!enabled || reveal.shown) return
    disarm()
    if (e.target !== e.currentTarget) return
    restRef.current = window.setTimeout(() => {
      restRef.current = null
      send('rest')
    }, REST_MS)
  }

  return {
    shown: enabled && reveal.shown,
    barRef,
    stripRef,
    barHandlers: {
      onMouseEnter: () => send('enter'),
      onMouseLeave: () => {
        disarm()
        send('leave')
      },
    },
    rowHandlers: { onMouseMove, onMouseDown: disarm, onMouseLeave: disarm },
    stripHandlers: {
      onFocus: () => {
        if (enabled) send('focus')
      },
      onBlur: (e) => {
        const next = e.relatedTarget
        if (next instanceof Node && !e.currentTarget.contains(next)) send('dismiss')
      },
    },
  }
}
