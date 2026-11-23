import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
  type SyntheticEvent,
} from 'react'

import type { DeckSlide, SlideLine } from '@/features/canvas/lib/cardDeck'
import {
  addMark,
  markAt,
  markBoxes,
  markOf,
  removeMark,
  sameMark,
  type MarkBox,
  type MarkEdit,
  type SlideMark,
} from '@/features/canvas/lib/deckMarks'
import { lineFont, quoteOf, quoteSpot, type Quote, type QuoteSpot, type TextPoint } from '@/features/canvas/lib/deckQuote'
import { cx } from '@/lib/cx'

import { follow } from '@/features/canvas/components/dom'

/** The text layer's font; its width is measured in the same one. */
const LINE_FONT = 'Helvetica, Arial, sans-serif'
const MEASURE_SIZE = 100

let measurer: CanvasRenderingContext2D | null | undefined

/** How wide `text` is at a 1px font, or 0 when it cannot be measured. */
export function widthOf(text: string): number {
  if (measurer === undefined) {
    measurer = document.createElement('canvas').getContext('2d')
    if (measurer) measurer.font = `${MEASURE_SIZE}px ${LINE_FONT}`
  }
  return measurer ? measurer.measureText(text).width / MEASURE_SIZE : 0
}

const END = Number.MAX_SAFE_INTEGER

const lineOf = (el: Element | null | undefined): number | null =>
  el instanceof HTMLElement && el.dataset.line !== undefined ? Number(el.dataset.line) : null

/** Whether a DOM point outside the layer lies before it in the page. */
function before(layer: HTMLElement, node: Node, offset: number): boolean {
  const around = document.createRange()
  around.selectNode(layer)
  const where = around.comparePoint(node, offset)
  return where < 0 || (where === 0 && offset === around.startOffset)
}

/**
 * Where a DOM selection point falls in the layer's lines. With `outside`, a point past the layer,
 * where a drag off the slide leaves it, lands on the nearer end of the text.
 */
function pointIn(layer: HTMLElement, node: Node | null, offset: number, outside: boolean): TextPoint | null {
  if (!node) return null
  if (!layer.contains(node)) {
    if (!outside) return null
    const start = before(layer, node, offset)
    const line = lineOf(start ? layer.firstElementChild : layer.lastElementChild)
    return line === null ? null : { line, offset: start ? 0 : END }
  }
  if (node === layer) {
    const at = Math.min(offset, layer.children.length - 1)
    const line = lineOf(layer.children[at])
    return line === null ? null : { line, offset: offset > at ? END : 0 }
  }
  const host = (node instanceof Element ? node : node.parentElement)?.closest<HTMLElement>('[data-line]')
  const line = lineOf(host)
  if (line === null) return null
  return { line, offset: node === host ? (offset === 0 ? 0 : END) : offset }
}

const ACTIONS_ROOM = 156
const REMOVE_ROOM = 80

const stop = (e: SyntheticEvent) => e.stopPropagation()

function Actions({ spot, room, children }: { spot: QuoteSpot; room: number; children: ReactNode }) {
  return (
    <div
      className="canvas-deck-actions"
      data-side={spot.side}
      style={{ left: `min(${spot.x * 100}%, calc(100% - ${room}px))`, top: `${spot.y * 100}%` }}
      onPointerDown={stop}
      onMouseDown={(e) => e.preventDefault()}
      onDoubleClick={stop}
    >
      {children}
    </div>
  )
}

const share = (n: number) => `${n * 100}%`

type Painted = MarkBox & { picked?: boolean }

interface MarkLayerProps {
  boxes: readonly Painted[]
  /** The build part the boxes lie in, which the layer covers. */
  at?: readonly [number, number, number, number]
  part?: number
  hidden?: boolean
}

export function MarkLayer({ boxes, at, part, hidden = false }: MarkLayerProps) {
  if (boxes.length === 0) return null
  const place = at && { left: share(at[0]), top: share(at[1]), width: share(at[2]), height: share(at[3]) }
  return (
    <div className={cx('canvas-deck-marks', { 'is-hidden': hidden })} data-part={part} style={place} aria-hidden>
      {boxes.map((b, i) => (
        <span
          key={i}
          className={cx('canvas-deck-mark', { 'is-picked': b.picked })}
          style={{ left: share(b.x), top: share(b.y), width: share(b.w), height: share(b.h) }}
        />
      ))}
    </div>
  )
}

/** Every highlight box on a slide, measured in the text layer's font. */
export const slideBoxes = (slide: DeckSlide): MarkBox[] =>
  (slide.marks ?? []).flatMap((mark) => markBoxes(slide.lines ?? [], mark, widthOf))

/** A slide's highlights over its picture, `picked` drawn stronger. */
export function SlideMarks({ slide, picked }: { slide: DeckSlide; picked?: SlideMark | null }) {
  const boxes = useMemo(
    () =>
      (slide.marks ?? []).flatMap((mark) => {
        const strong = picked != null && sameMark(picked, mark)
        return markBoxes(slide.lines ?? [], mark, widthOf).map((b) => ({ ...b, picked: strong }))
      }),
    [slide.lines, slide.marks, picked],
  )
  return <MarkLayer boxes={boxes} />
}

const same = (a: Quote | null, b: Quote | null) =>
  a === b || (a !== null && b !== null && a.text === b.text && a.first === b.first && a.last === b.last)

interface SlideTextProps {
  slide: DeckSlide
  /** Slide or Page. */
  noun: string
  /** Whether the text can be selected and quoted. */
  on: boolean
  onQuote: (text: string) => void
  onMarks: (edit: MarkEdit) => void
}

/**
 * A slide's text, invisible over its picture and its highlights, with Quote and Highlight for
 * what is selected of it and Remove for a highlight clicked.
 */
export function SlideText({ slide, noun, on, onQuote, onMarks }: SlideTextProps) {
  const layer = useRef<HTMLDivElement>(null)
  const [quote, setQuote] = useState<Quote | null>(null)
  const [picked, setPicked] = useState<SlideMark | null>(null)
  const [selecting, setSelecting] = useState(false)
  /** Whether the press under way began on a line while the text was selectable. */
  const armed = useRef(false)
  const ratio = slide.image.w / slide.image.h
  const shown = useMemo(
    () =>
      (slide.lines ?? []).flatMap((line, index): { line: SlideLine; index: number; size: number; leading: number }[] => {
        const font = lineFont(line, ratio, widthOf(line[4]))
        return font === null ? [] : [{ line, index, ...font }]
      }),
    [slide.lines, ratio],
  )
  /** The lines laid out, which alone can be selected and quoted. */
  const lines = useMemo(() => shown.map((s) => s.line), [shown])

  useEffect(() => {
    const el = layer.current
    if (!on || !el) return
    let taken: Quote | null = null
    const read = () => {
      const selection = window.getSelection()
      const a = selection && !selection.isCollapsed ? pointIn(el, selection.anchorNode, selection.anchorOffset, false) : null
      const b = a && selection ? pointIn(el, selection.focusNode, selection.focusOffset, true) : null
      const next = a && b ? quoteOf(lines, ratio, a, b) : null
      taken = next
      setQuote((was) => (same(was, next) ? was : next))
    }
    const copy = (e: ClipboardEvent) => {
      if (!taken || !e.clipboardData) return
      e.preventDefault()
      e.clipboardData.setData('text/plain', taken.text)
    }
    read()
    document.addEventListener('selectionchange', read)
    document.addEventListener('copy', copy)
    return () => {
      document.removeEventListener('selectionchange', read)
      document.removeEventListener('copy', copy)
      const selection = window.getSelection()
      if (selection?.anchorNode && el.contains(selection.anchorNode)) selection.removeAllRanges()
      setQuote(null)
      setPicked(null)
    }
  }, [on, lines, ratio])

  const hasText = shown.length > 0
  useEffect(() => {
    const el = layer.current
    if (!el) return
    const guard = (e: Event) => {
      if (!armed.current) e.preventDefault()
    }
    el.addEventListener('selectstart', guard)
    return () => el.removeEventListener('selectstart', guard)
  }, [hasText])

  if (!hasText) return null

  const start = (e: ReactPointerEvent<HTMLElement>) => {
    if (!on || e.button !== 0 || e.metaKey || e.ctrlKey) return
    e.stopPropagation()
    armed.current = true
    setSelecting(true)
    setPicked(null)
    follow(
      () => {},
      (ev) => {
        armed.current = false
        setSelecting(false)
        if (ev.type === 'pointerup') pick(ev)
      },
    )
  }
  const pick = (ev: PointerEvent) => {
    const el = layer.current
    const marks = slide.marks ?? []
    if (!el || marks.length === 0 || window.getSelection()?.isCollapsed === false) return
    const r = el.getBoundingClientRect()
    const point = { x: (ev.clientX - r.left) / r.width, y: (ev.clientY - r.top) / r.height }
    const at = markAt(slide.lines ?? [], marks, point, widthOf)
    setPicked(at < 0 ? null : marks[at])
  }
  const highlight = () => {
    const el = layer.current
    const selection = window.getSelection()
    const a = el && selection ? pointIn(el, selection.anchorNode, selection.anchorOffset, false) : null
    const b = el && a && selection ? pointIn(el, selection.focusNode, selection.focusOffset, true) : null
    const stored = (p: TextPoint) => ({ line: shown[p.line]?.index ?? p.line, offset: p.offset })
    const mark = a && b ? markOf(slide.lines ?? [], stored(a), stored(b)) : null
    selection?.removeAllRanges()
    if (mark) onMarks((marks) => addMark(marks, mark))
  }
  const kept = picked && slide.marks?.some((m) => sameMark(m, picked)) ? picked : null
  const remove = () => {
    if (kept) onMarks((marks) => removeMark(marks, kept))
    setPicked(null)
  }
  const take = () => {
    if (!quote) return
    window.getSelection()?.removeAllRanges()
    onQuote(quote.text)
  }
  const spot = quote && quoteSpot(lines, quote.first, quote.last)
  const keptSpot = !quote && kept && slide.lines ? quoteSpot(slide.lines, kept[0], kept[2]) : null

  return (
    <>
      <SlideMarks slide={slide} picked={on ? kept : null} />
      <div
        ref={layer}
        className={cx('canvas-deck-text', { 'is-on': on, 'is-selecting': selecting })}
        style={{ fontFamily: LINE_FONT }}
        onPointerDown={start}
        onDoubleClick={on ? (e) => e.stopPropagation() : undefined}
      >
        {shown.map(({ line: [x, y, , , text], size, leading }, i) => (
          <span
            key={i}
            className="canvas-deck-line"
            data-line={i}
            style={{ left: `${x * 100}%`, top: `${y * 100}%`, fontSize: `${size}em`, lineHeight: leading }}
          >
            {text}
          </span>
        ))}
      </div>
      {on && spot && !selecting && (
        <Actions spot={spot} room={ACTIONS_ROOM}>
          <button
            type="button"
            className="canvas-deck-action"
            title={`Add the selected text to this ${noun.toLowerCase()}’s notes`}
            onClick={take}
          >
            Quote
          </button>
          <button type="button" className="canvas-deck-action" title="Highlight the selected text" onClick={highlight}>
            Highlight
          </button>
        </Actions>
      )}
      {on && keptSpot && !selecting && (
        <Actions spot={keptSpot} room={REMOVE_ROOM}>
          <button type="button" className="canvas-deck-action" title="Remove this highlight" onClick={remove}>
            Remove
          </button>
        </Actions>
      )}
    </>
  )
}
