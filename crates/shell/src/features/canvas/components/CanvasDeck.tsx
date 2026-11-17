import { memo, useCallback, useLayoutEffect, useRef, type CSSProperties, type ReactNode } from 'react'
import { flushSync } from 'react-dom'

import { AiMarkdown } from '@/features/ai/components/AiMarkdown'
import { shownSlide, type CardDeck, type DeckSlide } from '@/features/canvas/lib/canvasDeck'
import { imageSrc } from '@/features/canvas/lib/canvasImages'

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
  onFlip: (at: number) => void
  onQuote: (text: string) => void
  onCheck: (line: number) => void
  onOpenLink: (href: string) => void
}

/** Scrolls the slide list just enough to show `row`, by layout so the canvas zoom does not skew it. */
function reveal(list: HTMLElement, row: HTMLElement) {
  const top = row.offsetTop
  const bottom = top + row.offsetHeight
  if (top < list.scrollTop) list.scrollTop = top
  else if (bottom > list.scrollTop + list.clientHeight) list.scrollTop = bottom - list.clientHeight
}

const Thumb = memo(function Thumb({ slide, at, shown, onFlip }: { slide: DeckSlide; at: number; shown: boolean; onFlip: (at: number) => void }) {
  return (
    <li className="canvas-deck-item">
      <button
        type="button"
        className="canvas-deck-thumb"
        aria-current={shown || undefined}
        aria-label={`Slide ${at + 1}`}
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
export function DeckView({ name, deck, sharp, editor, quotable, onFlip, onQuote, onCheck, onOpenLink }: DeckViewProps) {
  const at = shownSlide(deck)
  const slide = deck.slides[at]
  const list = useRef<HTMLOListElement>(null)
  useLayoutEffect(() => {
    const row = list.current?.children[at]
    if (list.current && row instanceof HTMLElement) reveal(list.current, row)
  }, [at])
  const notes = useRef<HTMLDivElement>(null)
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
      </div>
      <ol ref={list} className="canvas-deck-list" aria-label="Slides">
        {deck.slides.map((s, i) => (
          <Thumb key={i} slide={s} at={i} shown={i === at} onFlip={onFlip} />
        ))}
      </ol>
      <div className="canvas-deck-slide">
        <div className="canvas-deck-frame" style={{ '--ratio': slide.image.w / slide.image.h } as CSSProperties}>
          <img
            className="canvas-deck-picture"
            src={imageSrc(slide.image, sharp)}
            alt={`Slide ${at + 1} of ${deck.slides.length}`}
            draggable={false}
            decoding="async"
          />
          <SlideText key={at} slide={slide} on={quotable} onQuote={quote} />
        </div>
      </div>
      <div ref={notes} className="canvas-deck-notes" role="region" aria-label="Slide notes">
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
