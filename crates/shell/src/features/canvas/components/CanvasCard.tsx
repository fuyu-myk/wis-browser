import { memo, useCallback, useContext, useEffect, useRef, useState, type KeyboardEvent, type PointerEvent as ReactPointerEvent } from 'react'

import { AiMarkdown } from '@/features/ai/components/AiMarkdown'
import { type CanvasCard, type CardImage } from '@/features/canvas/lib/canvas'
import { titleOf } from '@/features/canvas/lib/canvasAgent'
import { DeckUnit, shownSlide } from '@/features/canvas/lib/canvasDeck'
import type { FilterRule, TableSort } from '@/features/canvas/lib/canvasTable'
import type { MarkEdit } from '@/features/canvas/lib/deckMarks'
import type { PageFinds } from '@/features/canvas/lib/deckFind'
import type { CellFinds } from '@/features/canvas/lib/tableFind'
import { addQuote } from '@/features/canvas/lib/deckQuote'
import { imageSrc } from '@/features/canvas/lib/canvasImages'
import type { Next } from '@/features/canvas/lib/canvasMindMap'
import { isDrawn } from '@/features/canvas/lib/canvasShapes'
import { continueTask, toggleTask, type Edit } from '@/features/canvas/lib/canvasTasks'
import { COLUMN_SCROLLERS, SIDE_SCROLLERS } from '@/features/canvas/lib/canvasWheel'
import { cx } from '@/lib/cx'
import { isWebUrl } from '@/lib/url'

import { DeckView } from '@/features/canvas/components/CanvasDeck'
import { HtmlFrame, HtmlPaused } from '@/features/canvas/components/CanvasHtml'
import { PageFound } from '@/features/canvas/components/PageFound'
import { TableView } from '@/features/canvas/components/CanvasTable'
import { ShapeOutline, ShapeText, useShapeHeight } from '@/features/canvas/components/NoteShape'
import { transformOf } from '@/features/canvas/components/dom'
import { DeckPresenter } from '@/features/canvas/hooks/useDeckShow'

export type Side = 'top' | 'right' | 'bottom' | 'left'

const SIDES: readonly Side[] = ['top', 'right', 'bottom', 'left']

export interface CardHandlers {
  register: (id: string, el: HTMLElement | null) => void
  link: (card: CanvasCard, side: Side, e: ReactPointerEvent<HTMLElement>) => void
  down: (card: CanvasCard, e: ReactPointerEvent<HTMLElement>) => void
  edit: (id: string) => void
  use: (id: string) => void
  resize: (card: CanvasCard, e: ReactPointerEvent<HTMLElement>) => void
  fit: (id: string) => void
  restore: (id: string) => void
  commit: (id: string, text: string) => void
  next: (id: string, text: string, way: Next) => void
  check: (id: string, line: number) => void
  flip: (id: string, at: number) => void
  notes: (id: string, slide: number, edit: (notes: string) => string) => void
  marks: (id: string, slide: number, edit: MarkEdit) => void
  sheet: (id: string, at: number) => void
  sort: (id: string, sheet: number, sort: TableSort | null) => void
  filter: (id: string, sheet: number, column: number, rule: FilterRule | null) => void
}

interface CardProps {
  card: CanvasCard
  selected: boolean
  /** Whether a deck is the only card selected, so its slide's text can be quoted. */
  alone: boolean
  editing: boolean
  live: boolean
  paused: boolean
  /** Whether an image card is drawn larger than its preview. */
  sharp: boolean
  found?: CellFinds | PageFinds
  handlers: CardHandlers
}

/** An image card's picture; the full image falls back to the preview when it fails. */
function Picture({ image, name, full, className }: { image: CardImage; name: string; full: boolean; className: string }) {
  const [failed, setFailed] = useState<readonly string[]>([])
  const wanted = imageSrc(image, full)
  const src = failed.includes(wanted) ? imageSrc(image, false) : wanted
  if (failed.includes(src)) return <span className="canvas-image-missing">Image unavailable</span>
  return (
    <img
      className={className}
      src={src}
      alt={name}
      draggable={false}
      decoding="async"
      loading="lazy"
      onError={() => setFailed((was) => (was.includes(src) ? was : [...was, src]))}
    />
  )
}

/** A collapsed card: an initial, `</>` for a visual or the picture itself, and its title beneath. */
function Folded({ card }: { card: CanvasCard }) {
  const title = titleOf(card) || 'Untitled'
  const picture = card.image ?? (card.deck && card.deck.slides[shownSlide(card.deck)].image)
  if (picture) {
    return (
      <>
        <Picture image={picture} name={title} full={false} className="canvas-folded-image" />
        <span className="canvas-folded-label">{title}</span>
      </>
    )
  }
  return (
    <>
      <span className="canvas-folded-glyph" aria-hidden>
        {card.kind === 'html' ? '</>' : (title.match(/[\p{L}\p{N}]/u)?.[0] ?? Array.from(title)[0]).toUpperCase()}
      </span>
      <span className="canvas-folded-label">{title}</span>
    </>
  )
}

function openLink(href: string) {
  if (isWebUrl(href)) window.open(href, '_blank', 'noopener,noreferrer')
}

function onBlockScrollbar(e: ReactPointerEvent<HTMLElement>): boolean {
  const el = e.target
  if (!(el instanceof HTMLElement)) return false
  const across = el.matches(SIDE_SCROLLERS) && el.scrollWidth > el.clientWidth && e.nativeEvent.offsetY >= el.clientHeight
  const down = el.matches(COLUMN_SCROLLERS) && el.scrollHeight > el.clientHeight && e.nativeEvent.offsetX >= el.clientWidth
  return across || down
}

export const Card = memo(function Card({ card, selected, alone, editing, live, paused, sharp, found, handlers }: CardProps) {
  const html = card.kind === 'html'
  const image = card.image
  const still = !editing && !live
  const { id } = card
  const root = useRef<HTMLElement | null>(null)
  const ref = useCallback(
    (el: HTMLElement | null) => {
      root.current = el
      handlers.register(id, el)
    },
    [handlers, id],
  )
  const folded = card.collapsed !== undefined
  const shape = folded ? undefined : card.shape
  const shaped = useShapeHeight(shape, card.h ?? 0, editing, root, folded)
  const check = useCallback((line: number) => handlers.check(id, line), [handlers, id])
  const deck = folded ? undefined : card.deck
  const at = deck ? shownSlide(deck) : 0
  const flip = useCallback((slide: number) => handlers.flip(id, slide), [handlers, id])
  const tick = useCallback((line: number) => handlers.notes(id, at, (notes) => toggleTask(notes, line)), [handlers, id, at])
  const marks = useCallback((edit: MarkEdit) => handlers.marks(id, at, edit), [handlers, id, at])
  const table = folded ? undefined : card.table
  const sheet = useCallback((to: number) => handlers.sheet(id, to), [handlers, id])
  const sort = useCallback((on: number, by: TableSort | null) => handlers.sort(id, on, by), [handlers, id])
  const filter = useCallback(
    (on: number, column: number, rule: FilterRule | null) => handlers.filter(id, on, column, rule),
    [handlers, id],
  )
  const cells = found && 'cells' in found ? found : undefined
  const pages = found && !('cells' in found) ? found : undefined
  const presenter = useContext(DeckPresenter)
  const [quoted, setQuoted] = useState(false)
  if (quoted && !editing) setQuoted(false)
  const quote = useCallback(
    (text: string) => {
      handlers.notes(id, at, (notes) => addQuote(notes, text))
      setQuoted(true)
      handlers.edit(id)
    },
    [handlers, id, at],
  )
  return (
    <div
      className={cx('canvas-card', {
        'is-html': html,
        'is-selected': selected || live,
        'is-editing': editing,
        'is-live': live,
        'is-drawn': shape !== undefined && isDrawn(shape),
        'is-collapsed': folded,
        'is-image': image !== undefined,
        'is-deck': deck !== undefined,
        'is-table': table !== undefined,
      })}
      data-card={card.id}
      data-color={card.color}
      data-shape={shape}
      ref={ref}
      style={{
        width: card.w,
        height: html || image || deck || table || folded ? card.h : undefined,
        transform: transformOf(card.x, card.y),
      }}
      onPointerDown={
        still
          ? (e) => {
              if (onBlockScrollbar(e)) e.stopPropagation()
              else handlers.down(card, e)
            }
          : undefined
      }
      onDoubleClick={(e) => {
        e.stopPropagation()
        if (!still) return
        if (folded) handlers.restore(card.id)
        else if (html) handlers.use(card.id)
        else if (!image && !table) handlers.edit(card.id)
      }}
    >
      {shape && shaped.height !== undefined && <ShapeOutline shape={shape} w={card.w} h={shaped.height} />}
      {folded ? (
        <Folded card={card} />
      ) : image ? (
        card.caption ? (
          <figure className="canvas-captioned">
            <Picture image={image} name={card.text || 'Image'} full={sharp} className="canvas-image" />
            {pages && card.lines && <PageFound lines={card.lines} image={image} found={pages} />}
            <figcaption className="canvas-caption" aria-hidden>
              {card.text}
            </figcaption>
          </figure>
        ) : (
          <Picture image={image} name={card.text || 'Image'} full={sharp} className="canvas-image" />
        )
      ) : deck ? (
        <DeckView
          name={card.text || 'Deck'}
          deck={deck}
          sharp={sharp}
          editor={
            editing ? (
              <CardEditor
                text={`${deck.slides[at].notes ?? ''}${quoted ? '\n\n' : ''}`}
                label={`${DeckUnit(deck)} notes`}
                onDone={(text) => handlers.notes(id, at, () => text)}
              />
            ) : undefined
          }
          quotable={selected && alone && still}
          found={pages}
          onFlip={flip}
          onQuote={quote}
          onMarks={marks}
          onCheck={tick}
          onOpenLink={openLink}
          onPresent={presenter ? () => presenter.present(id) : undefined}
          onMenu={presenter ? (at) => presenter.menu(id, at) : undefined}
        />
      ) : table ? (
        <TableView
          name={card.text || 'Table'}
          table={table}
          onSheet={sheet}
          onSort={sort}
          onFilter={filter}
          found={cells}
        />
      ) : editing ? (
        <CardEditor
          text={card.text}
          code={html}
          onDone={(text) => handlers.commit(card.id, text)}
          onNext={html ? undefined : (text, way) => handlers.next(card.id, text, way)}
        />
      ) : html && paused ? (
        <HtmlPaused title={titleOf(card)} />
      ) : html ? (
        <HtmlFrame html={card.text} live={live} />
      ) : shape ? (
        <ShapeText text={card.text} onOpenLink={openLink} onCheck={check} textRef={shaped.textRef} />
      ) : (
        <AiMarkdown text={card.text} onOpenLink={openLink} onCheck={check} />
      )}
      {html && selected && still && !folded && (
        <button
          type="button"
          className="canvas-html-edit"
          title="Edit HTML"
          onPointerDown={(e) => e.stopPropagation()}
          onDoubleClick={(e) => e.stopPropagation()}
          onClick={() => handlers.edit(card.id)}
        >
          {'</>'}
        </button>
      )}
      {live && <span className="canvas-html-hint">Esc to leave</span>}
      {!editing && !folded && (
        <span
          className="canvas-card-resize"
          title="Drag to resize, double-click to fit"
          onPointerDown={(e) => handlers.resize(card, e)}
          onDoubleClick={(e) => {
            e.stopPropagation()
            handlers.fit(card.id)
          }}
        />
      )}
      {still &&
        SIDES.map((side) => (
          <span
            key={side}
            className="canvas-handle"
            data-side={side}
            onPointerDown={(e) => handlers.link(card, side, e)}
          />
        ))}
    </div>
  )
})

interface CardEditorProps {
  text: string
  code?: boolean
  label?: string
  onDone: (text: string) => void
  onNext?: (text: string, way: Next) => void
}

/** Tab for a child, Cmd+Enter for a sibling. */
function nextOf(e: KeyboardEvent<HTMLTextAreaElement>): Next | null {
  const mod = e.metaKey || e.ctrlKey
  if (e.nativeEvent.isComposing || e.altKey || e.shiftKey) return null
  if (e.key === 'Tab' && !mod) return 'child'
  return e.key === 'Enter' && mod ? 'sibling' : null
}

/** Makes `edit` as typing would. */
function apply(el: HTMLTextAreaElement, edit: Edit): void {
  el.setSelectionRange(edit.from, edit.to)
  const done = edit.insert === '' ? document.execCommand('delete') : document.execCommand('insertText', false, edit.insert)
  if (!done) el.setRangeText(edit.insert, edit.from, edit.to, 'end')
}

function taskEnter(e: KeyboardEvent<HTMLTextAreaElement>): boolean {
  const el = e.currentTarget
  if (e.key !== 'Enter' || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey || e.nativeEvent.isComposing) return false
  const edit = el.selectionStart === el.selectionEnd ? continueTask(el.value, el.selectionStart) : null
  if (!edit) return false
  e.preventDefault()
  apply(el, edit)
  return true
}

export function CardEditor({ text, code = false, label, onDone, onNext }: CardEditorProps) {
  const ref = useRef<HTMLTextAreaElement>(null)
  const handed = useRef(false)
  const fit = () => {
    const el = ref.current
    if (!el || code) return
    el.style.height = 'auto'
    el.style.height = `${el.scrollHeight}px`
  }
  useEffect(() => {
    const el = ref.current
    if (!el) return
    fit()
    el.focus({ preventScroll: true })
    if (code) el.select()
    else el.setSelectionRange(el.value.length, el.value.length)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])
  return (
    <textarea
      ref={ref}
      className={cx('canvas-card-editor', { 'is-code': code })}
      defaultValue={text}
      aria-label={label ?? (code ? 'Card HTML' : 'Card text')}
      placeholder={code ? 'Paste or write HTML' : 'Write in Markdown'}
      spellCheck={!code}
      onInput={fit}
      onBlur={(e) => {
        if (!handed.current) onDone(e.currentTarget.value)
      }}
      onPointerDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        if (e.key === 'Escape') e.currentTarget.blur()
        if (!code && taskEnter(e)) return fit()
        const way = onNext ? nextOf(e) : null
        if (!way || !onNext) return
        e.preventDefault()
        if (e.currentTarget.value.trim() === '') return
        handed.current = true
        onNext(e.currentTarget.value, way)
      }}
    />
  )
}
