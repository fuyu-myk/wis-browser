import { Fragment, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from 'react'

import type { CanvasDoc } from '@/features/canvas/lib/canvas'
import { DeckUnit, type CardDeck } from '@/features/canvas/lib/canvasDeck'
import type { DeckSlide } from '@/features/canvas/lib/cardDeck'
import { imageSrc } from '@/features/canvas/lib/canvasImages'
import { marksByPart } from '@/features/canvas/lib/deckMarks'
import { motionFrames, partMotion, transitionFrames } from '@/features/canvas/lib/deckMotion'
import { partShown, passes, showKey, showMove, stepsOf, type ShowMove, type ShowPlace } from '@/features/canvas/lib/deckShow'
import { cx } from '@/lib/cx'

import { CanvasMenu } from '@/features/canvas/components/CanvasMenu'
import { MarkLayer, slideBoxes } from '@/features/canvas/components/SlideText'
import type { DeckShowState } from '@/features/canvas/hooks/useDeckShow'

/** How long the bar and the pointer stay after the pointer stops. */
const LINGER_MS = 2000
/** The canvas's own copy, cut and paste would act on the cards under the show. */
const CLIPBOARD = ['copy', 'cut', 'paste'] as const

interface Moved {
  plays: boolean
  to: ShowPlace
}

interface DeckShowProps {
  name: string
  deck: CardDeck
  at: number
  step: number
  full: boolean
  onMove: (place: ShowPlace) => void
  onLeave: () => void
}

/** A deck presented over the whole canvas, or the whole screen, a slide and a build at a time. */
function DeckShow({ name, deck, at, step, full: opensFull, onMove, onLeave }: DeckShowProps) {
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
  const played = Math.min(step, stepsOf(slide))
  const [passing, setPassing] = useState<ShowPlace | null>(null)
  const latest = useRef({ deck, shown, played, passing, onMove, onLeave })
  latest.current = { deck, shown, played, passing, onMove, onLeave }
  const moved = useRef<Moved | null>({ plays: true, to: { at: shown, step: played } })
  const playing = useRef<Animation[]>([])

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
  const go = useCallback((move: ShowMove) => {
    const { deck, shown, played, onMove } = latest.current
    const from = { at: shown, step: played }
    const to = showMove(deck.slides, from, move)
    const changed = to.at !== shown || to.step !== played
    moved.current = changed ? { plays: move === 'next', to } : null
    if (changed) setPassing(passes(deck.slides, from, to, move) ? from : null)
    onMove(to)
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

  useLayoutEffect(() => {
    for (const animation of playing.current) animation.finish()
    playing.current = []
    const move = moved.current
    moved.current = null
    const { deck, passing } = latest.current
    const slide = deck.slides[shown]
    const face = root.current?.querySelector<HTMLElement>('.canvas-show-face:not(.is-passing)')
    const plays = move?.plays && move.to.at === shown && move.to.step === played && slide && face?.animate
    if (!plays || played !== 0 || !slide.transition) {
      if (passing) setPassing(null)
    }
    if (!plays) return
    const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches
    let after = 0
    if (played === 0 && slide.transition) {
      const { incoming, outgoing, timing } = transitionFrames(slide.transition, still)
      const coming = face.animate(incoming, timing)
      playing.current.push(coming)
      const gone = root.current?.querySelector<HTMLElement>('.canvas-show-face.is-passing')
      if (outgoing && gone) playing.current.push(gone.animate(outgoing, timing))
      coming.finished.then(
        () => setPassing((now) => (now === passing ? null : now)),
        () => {},
      )
      after = slide.transition.dur
    }
    const parts = face.querySelectorAll<HTMLImageElement>('.canvas-show-part')
    slide.build?.layers.forEach((layer, i) => {
      const part = parts[i]
      const motion = partMotion(layer, played)
      if (!part || !motion) return
      const { frames, timing } = motionFrames(motion.motion, layer.at, motion.entering, still)
      const marks = face.querySelector<HTMLElement>(`.canvas-deck-marks[data-part="${i}"]`)
      for (const el of marks ? [part, marks] : [part]) {
        playing.current.push(el.animate(frames, { ...timing, delay: (timing.delay ?? 0) + after }))
      }
    })
  }, [shown, played])

  useEffect(() => {
    for (const part of root.current?.querySelectorAll<HTMLImageElement>('.canvas-show-part') ?? []) {
      part.decode().catch(() => {})
    }
    for (const near of [deck.slides[shown + 1], deck.slides[shown - 1]]) {
      const pictures = near?.build ? [near.build.base, ...near.build.layers.map((l) => l.image)] : near ? [near.image] : []
      for (const picture of pictures) {
        const image = new Image()
        image.src = imageSrc(picture, true)
        if (near?.build) image.decode().catch(() => {})
      }
    }
  }, [deck, shown])

  const atStart = shown === 0 && played === 0
  const atEnd = shown === total - 1 && played === stepsOf(slide)
  const noun = DeckUnit(deck)
  const label = `${noun} ${shown + 1} of ${total}`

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
      <div className="canvas-show-frame" style={{ '--ratio': slide.image.w / slide.image.h } as CSSProperties}>
        {passing && passing.at !== shown && deck.slides[passing.at] && (
          <SlideFace key={passing.at} slide={deck.slides[passing.at]} step={passing.step} label="" passing />
        )}
        <SlideFace key={shown} slide={slide} step={played} label={label} />
      </div>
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
        <button type="button" aria-label={`Previous ${noun.toLowerCase()}`} disabled={atStart} onClick={() => go('back')}>
          <svg viewBox="0 0 16 16" aria-hidden>
            <path d="M10 3.5L5.5 8l4.5 4.5" />
          </svg>
        </button>
        <span className="canvas-show-count" aria-live="polite">
          {shown + 1} / {total}
          {slide.build && slide.build.steps > 0 && (
            <span className="canvas-sr-only">
              , step {played} of {slide.build.steps}
            </span>
          )}
        </span>
        <button type="button" aria-label={`Next ${noun.toLowerCase()}`} disabled={atEnd} onClick={() => go('next')}>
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

interface SlideFaceProps {
  slide: DeckSlide
  step: number
  label: string
  passing?: boolean
}

/** A slide as it shows once `step` clicks have played; `passing` while a transition takes it away. */
function SlideFace({ slide, step, label, passing = false }: SlideFaceProps) {
  const marks = useMemo(() => marksByPart(slideBoxes(slide), slide.build?.layers ?? []), [slide])
  return (
    <div className={cx('canvas-show-face', { 'is-passing': passing })} aria-hidden={passing || undefined}>
      {slide.build ? (
        <>
          <img className="canvas-show-picture" src={imageSrc(slide.build.base, true)} alt={label} draggable={false} />
          <MarkLayer boxes={marks.base} />
          {slide.build.layers.map((layer, i) => (
            <Fragment key={i}>
              <img
                className={cx('canvas-show-part', { 'is-hidden': !partShown(layer, step) })}
                style={{
                  left: `${layer.at[0] * 100}%`,
                  top: `${layer.at[1] * 100}%`,
                  width: `${layer.at[2] * 100}%`,
                  height: `${layer.at[3] * 100}%`,
                }}
                src={imageSrc(layer.image, true)}
                alt=""
                decoding="sync"
                draggable={false}
              />
              <MarkLayer boxes={marks.parts[i]} at={layer.at} part={i} hidden={!partShown(layer, step)} />
            </Fragment>
          ))}
        </>
      ) : (
        <>
          <img className="canvas-show-picture" src={imageSrc(slide.image, false)} alt="" draggable={false} />
          <img className="canvas-show-picture" src={imageSrc(slide.image, true)} alt={label} draggable={false} />
          <MarkLayer boxes={marks.base} />
        </>
      )}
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
        step={showing.step}
        full={showing.full}
        onMove={show.move}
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
