import {
  memo,
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  type CSSProperties,
  type ReactNode,
  type SyntheticEvent,
} from 'react'
import { flushSync } from 'react-dom'

import { AiMarkdown } from '@/features/ai/components/AiMarkdown'
import { DeckUnit, shownSlide, type CardDeck, type DeckSlide } from '@/features/canvas/lib/canvasDeck'
import { imageSrc } from '@/features/canvas/lib/canvasImages'
import type { PageFinds } from '@/features/canvas/lib/deckFind'
import type { MarkEdit } from '@/features/canvas/lib/deckMarks'

import { FoundLayer, useNotesFound } from '@/features/canvas/components/PageFound'
import { SlideText } from '@/features/canvas/components/SlideText'

interface DeckViewProps {
  name: string
  deck: CardDeck
  /** Whether the shown slide is drawn larger than its preview. */
  sharp: boolean
  /** The notes editor, while the card is being edited. */
  editor?: ReactNode
  /** Whether the slide's text can be selected and quoted. */
  quotable: boolean
  found?: PageFinds
  onFlip: (at: number) => void
  onQuote: (text: string) => void
  onMarks: (edit: MarkEdit) => void
  onCheck: (line: number) => void
  onOpenLink: (href: string) => void
  onPresent?: () => void
  onMenu?: (at: { x: number; y: number }) => void
}

const stop = (e: SyntheticEvent) => e.stopPropagation()

/** Scrolls the slide list just enough to show `row`, by layout so the canvas zoom does not skew it. */
function reveal(list: HTMLElement, row: HTMLElement) {
  const top = row.offsetTop
  const bottom = top + row.offsetHeight
  if (top < list.scrollTop) list.scrollTop = top
  else if (bottom > list.scrollTop + list.clientHeight) list.scrollTop = bottom - list.clientHeight
}

interface ThumbProps {
  slide: DeckSlide
  at: number
  shown: boolean
  found: boolean
  /** Slide or Page. */
  noun: string
  onFlip: (at: number) => void
}

const Thumb = memo(function Thumb({ slide, at, shown, found, noun, onFlip }: ThumbProps) {
  return (
    <li className="canvas-deck-item" data-found={found || undefined}>
      <button
        type="button"
        className="canvas-deck-thumb"
        aria-current={shown || undefined}
        aria-label={`${noun} ${at + 1}`}
        data-slide={at}
        onClick={() => onFlip(at)}
        onDoubleClick={(e) => e.stopPropagation()}
      >
        <img
          src={imageSrc(slide.image, false)}
          alt=""
          draggable={false}
          decoding="async"
          loading="lazy"
          style={{ aspectRatio: `${slide.image.w} / ${slide.image.h}` }}
        />
      </button>
      <span className="canvas-deck-number" aria-hidden>
        {at + 1}
      </span>
    </li>
  )
})

/** A deck card's face: its name, the slide list, the slide shown and that slide's notes. */
export function DeckView({
  name,
  deck,
  sharp,
  editor,
  quotable,
  found,
  onFlip,
  onQuote,
  onMarks,
  onCheck,
  onOpenLink,
  onPresent,
  onMenu,
}: DeckViewProps) {
  const at = shownSlide(deck)
  const slide = deck.slides[at]
  const noun = DeckUnit(deck)
  const list = useRef<HTMLOListElement>(null)
  useLayoutEffect(() => {
    const row = list.current?.children[at]
    if (list.current && row instanceof HTMLElement) reveal(list.current, row)
  }, [at])
  const notes = useRef<HTMLDivElement>(null)
  useNotesFound(notes, found, at, editor ? undefined : slide.notes)
  const matches = found?.found
  const pages = useMemo(() => new Set(matches?.map((f) => f.slide)), [matches])
  const quote = useCallback(
    (text: string) => {
      flushSync(() => onQuote(text))
      if (notes.current) notes.current.scrollTop = notes.current.scrollHeight
    },
    [onQuote],
  )
  return (
    <div className="canvas-deck">
      <div className="canvas-deck-head">
        <span className="canvas-deck-name">{name}</span>
        <span className="canvas-deck-count" aria-live="polite">
          {at + 1} / {deck.slides.length}
        </span>
        {onPresent && onMenu && (
          <span className="canvas-deck-play">
            <button
              type="button"
              className="canvas-deck-present"
              aria-label="Present"
              title="Present"
              onPointerDown={stop}
              onDoubleClick={stop}
              onClick={onPresent}
            >
              <svg viewBox="0 0 16 16" aria-hidden>
                <path d="M5 3.2v9.6L12.6 8z" />
              </svg>
            </button>
            <button
              type="button"
              className="canvas-deck-more"
              aria-label="More ways to present"
              aria-haspopup="menu"
              title="More ways to present"
              onPointerDown={stop}
              onDoubleClick={stop}
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect()
                onMenu({ x: r.left, y: r.bottom + 4 })
              }}
            >
              <svg viewBox="0 0 16 16" aria-hidden>
                <path d="M4.5 6.5L8 10l3.5-3.5" />
              </svg>
            </button>
          </span>
        )}
      </div>
      <ol ref={list} className="canvas-deck-list" aria-label="Slides">
        {deck.slides.map((s, i) => (
          <Thumb key={i} slide={s} at={i} shown={i === at} found={pages.has(i)} noun={noun} onFlip={onFlip} />
        ))}
      </ol>
      <div className="canvas-deck-slide">
        <div className="canvas-deck-frame" style={{ '--ratio': slide.image.w / slide.image.h } as CSSProperties}>
          <img
            className="canvas-deck-picture"
            src={imageSrc(slide.image, sharp)}
            alt={`${noun} ${at + 1} of ${deck.slides.length}`}
            draggable={false}
            decoding="async"
          />
          {found && <FoundLayer lines={slide.lines} found={found} slide={at} />}
          <SlideText key={at} slide={slide} noun={noun} on={quotable} onQuote={quote} onMarks={onMarks} />
        </div>
      </div>
      <div ref={notes} className="canvas-deck-notes" role="region" aria-label={`${noun} notes`}>
        {editor ??
          (slide.notes ? (
            <AiMarkdown text={slide.notes} onOpenLink={onOpenLink} onCheck={onCheck} />
          ) : (
            <p className="canvas-deck-hint">Double-click to add notes</p>
          ))}
      </div>
    </div>
  )
}
