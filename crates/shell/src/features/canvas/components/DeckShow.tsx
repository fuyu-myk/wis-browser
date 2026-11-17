import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'

import type { CanvasDoc } from '@/features/canvas/lib/canvas'
import type { CardDeck } from '@/features/canvas/lib/canvasDeck'
import { imageSrc } from '@/features/canvas/lib/canvasImages'
import { showKey, showStep } from '@/features/canvas/lib/deckShow'
import { cx } from '@/lib/cx'

import { CanvasMenu } from '@/features/canvas/components/CanvasMenu'
import type { DeckShowState } from '@/features/canvas/hooks/useDeckShow'

/** How long the bar and the pointer stay after the pointer stops. */
const LINGER_MS = 2000
/** The canvas's own copy, cut and paste would act on the cards under the show. */
const CLIPBOARD = ['copy', 'cut', 'paste'] as const

interface DeckShowProps {
  name: string
  deck: CardDeck
  at: number
  full: boolean
  onAt: (at: number) => void
  onLeave: () => void
}

/** A deck presented over the whole canvas, or the whole screen, one slide at a time. */
function DeckShow({ name, deck, at, full: opensFull, onAt, onLeave }: DeckShowProps) {
  const root = useRef<HTMLDivElement>(null)
  const [full, setFull] = useState(false)
  /** Whether full screen was asked for. */
  const wanted = useRef(false)
  /** Whether full screen is being entered or left. */
  const changing = useRef(false)
  const [awake, setAwake] = useState(true)
  const onBar = useRef(false)
  const timer = useRef<number | undefined>(undefined)
  const total = deck.slides.length
  const shown = Math.min(at, total - 1)
  const slide = deck.slides[shown]
  const latest = useRef({ shown, total, onAt, onLeave })
  latest.current = { shown, total, onAt, onLeave }

  const toggle = useCallback(() => {
    const el = root.current
    if (changing.current || !el) return
    if (wanted.current) {
      wanted.current = false
      if (!document.fullscreenElement) return
      changing.current = true
      document.exitFullscreen().catch(() => {
        changing.current = false
      })
    } else if (typeof el.requestFullscreen === 'function') {
      wanted.current = true
      changing.current = true
      el.requestFullscreen().catch(() => {
        wanted.current = false
        changing.current = false
      })
    }
  }, [])
  const leave = useCallback(() => {
    wanted.current = false
    if (document.fullscreenElement) document.exitFullscreen().catch(() => {})
    latest.current.onLeave()
  }, [])
  const go = useCallback((move: Parameters<typeof showStep>[2]) => {
    const { shown, total, onAt } = latest.current
    onAt(showStep(shown, total, move))
  }, [])
  const wake = useCallback(() => {
    setAwake(true)
    window.clearTimeout(timer.current)
    timer.current = window.setTimeout(() => setAwake(onBar.current), LINGER_MS)
  }, [])

  useLayoutEffect(() => {
    const el = root.current
    const before = document.activeElement
    const covered = [...(el?.parentElement?.children ?? [])].filter((c) => c !== el && !c.hasAttribute('inert'))
    for (const c of covered) c.setAttribute('inert', '')
    el?.focus({ preventScroll: true })
    if (opensFull) toggle()
    return () => {
      if (el && document.fullscreenElement === el) document.exitFullscreen().catch(() => {})
      for (const c of covered) c.removeAttribute('inert')
      if (before instanceof HTMLElement) before.focus({ preventScroll: true })
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  useEffect(() => {
    wake()
    const onKey = (e: KeyboardEvent) => {
      const key = showKey(e)
      if (key === null) {
        if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'a') e.preventDefault()
        return
      }
      e.preventDefault()
      e.stopPropagation()
      if (key === 'leave') leave()
      else if (key === 'full') {
        if (!e.repeat) toggle()
      } else go(key)
    }
    const onChange = () => {
      changing.current = false
      const now = root.current !== null && document.fullscreenElement === root.current
      setFull(now)
      if (!now && wanted.current) leave()
    }
    const swallow = (e: Event) => {
      e.preventDefault()
      e.stopPropagation()
    }
    window.addEventListener('keydown', onKey, true)
    for (const type of CLIPBOARD) window.addEventListener(type, swallow, true)
    document.addEventListener('fullscreenchange', onChange)
    return () => {
      window.removeEventListener('keydown', onKey, true)
      for (const type of CLIPBOARD) window.removeEventListener(type, swallow, true)
      document.removeEventListener('fullscreenchange', onChange)
      window.clearTimeout(timer.current)
    }
  }, [wake, leave, toggle, go])

  useEffect(() => {
    for (const near of [deck.slides[shown + 1], deck.slides[shown - 1]]) {
      if (near) new Image().src = imageSrc(near.image, true)
    }
  }, [deck, shown])

  return (
    <div
      ref={root}
      className={cx('canvas-show', { 'is-awake': awake })}
      role="dialog"
      aria-modal="true"
      aria-label={`Presenting ${name}`}
      tabIndex={-1}
      onPointerMove={wake}
      onContextMenu={(e) => e.preventDefault()}
    >
      <img className="canvas-show-picture" src={imageSrc(slide.image, false)} alt="" draggable={false} />
      <img
        key={shown}
        className="canvas-show-picture"
        src={imageSrc(slide.image, true)}
        alt={`Slide ${shown + 1} of ${total}`}
        draggable={false}
      />
      <div
        className="canvas-show-bar"
        onPointerEnter={() => {
          onBar.current = true
        }}
        onPointerLeave={() => {
          onBar.current = false
          wake()
        }}
      >
        <button type="button" aria-label="Previous slide" disabled={shown === 0} onClick={() => go('back')}>
          <svg viewBox="0 0 16 16" aria-hidden>
            <path d="M10 3.5L5.5 8l4.5 4.5" />
          </svg>
        </button>
        <span className="canvas-show-count" aria-live="polite">
          {shown + 1} / {total}
        </span>
        <button type="button" aria-label="Next slide" disabled={shown === total - 1} onClick={() => go('next')}>
          <svg viewBox="0 0 16 16" aria-hidden>
            <path d="M6 3.5L10.5 8 6 12.5" />
          </svg>
        </button>
        <button
          type="button"
          aria-label={full ? 'Leave full screen' : 'Full screen'}
          aria-keyshortcuts="F"
          title={full ? 'Leave full screen (F)' : 'Full screen (F)'}
          onClick={toggle}
        >
          <svg viewBox="0 0 16 16" aria-hidden>
            <path d={full ? 'M6 2.5v3.5H2.5M10 2.5v3.5h3.5M6 13.5V10H2.5M10 13.5V10h3.5' : 'M2.5 6V2.5H6M13.5 6V2.5H10M2.5 10v3.5H6M13.5 10v3.5H10'} />
          </svg>
        </button>
        <button type="button" aria-label="Stop presenting" aria-keyshortcuts="Escape" title="Stop presenting (Esc)" onClick={leave}>
          <svg viewBox="0 0 16 16" aria-hidden>
            <path d="M4 4l8 8M12 4l-8 8" />
          </svg>
        </button>
      </div>
    </div>
  )
}

/** The deck being presented, or the menu of a deck's play button. */
export function DeckShowLayer({ doc, show }: { doc: CanvasDoc; show: DeckShowState }) {
  const { showing, menu, presenter, leave } = show
  const card = showing && doc.cards.find((c) => c.id === showing.id)
  const deck = card?.deck && card.deck.slides.length > 0 ? card.deck : null
  const gone = showing !== null && deck === null
  useEffect(() => {
    if (gone) leave()
  }, [gone, leave])
  if (showing && card && deck) {
    return (
      <DeckShow
        name={card.text || 'Deck'}
        deck={deck}
        at={showing.at}
        full={showing.full}
        onAt={show.move}
        onLeave={show.leave}
      />
    )
  }
  if (!menu) return null
  const items = [
    { label: 'Present from the start', run: () => presenter.present(menu.id, { start: true }) },
    { label: 'Present full screen', shortcut: 'F', keys: 'F', run: () => presenter.present(menu.id, { full: true }) },
  ]
  return <CanvasMenu x={menu.x} y={menu.y} items={items} onClose={show.closeMenu} />
}
