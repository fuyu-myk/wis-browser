import { useLayoutEffect, useRef, useState, type RefObject } from 'react'

import { AiMarkdown } from '@/features/ai/components/AiMarkdown'
import { outline, shapeHeight, type NoteShape } from '@/features/canvas/lib/canvasShapes'

interface ShapeTextProps {
  text: string
  onOpenLink: (href: string) => void
  onCheck?: (line: number) => void
  textRef?: RefObject<HTMLDivElement>
}

/** A shaped note's text, in the block its shape insets (canvas.css). */
export function ShapeText({ text, onOpenLink, onCheck, textRef }: ShapeTextProps) {
  return (
    <div ref={textRef} className="canvas-shape-text">
      <AiMarkdown text={text} onOpenLink={onOpenLink} onCheck={onCheck} />
    </div>
  )
}

/** The outline a drawn shape paints behind its text, in the note's own pixels. */
export function ShapeOutline({ shape, w, h }: { shape: NoteShape; w: number; h: number }) {
  const path = outline(shape, w, h)
  if (!path) return null
  return (
    <svg className="canvas-shape" viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" aria-hidden>
      <path d={path.body} />
      {path.detail && <path className="canvas-shape-detail" d={path.detail} />}
    </svg>
  )
}

/** 
 * A shaped note's height as drawn: its own, or taller when its text needs it.
 * The card element's height is also written on every render; a drag in progress
 * (`data-sizing`) is left alone.
 */
export function useShapeHeight(
  shape: NoteShape | undefined,
  base: number,
  editing: boolean,
  card: RefObject<HTMLElement>,
  held = false,
): { textRef: RefObject<HTMLDivElement>; height: number | undefined } {
  const textRef = useRef<HTMLDivElement>(null)
  const [textHeight, setTextHeight] = useState(0)
  const height = shape ? shapeHeight(shape, textHeight, base) : undefined

  useLayoutEffect(() => {
    const el = textRef.current
    if (!shape || !el) return
    const read = () => setTextHeight(el.offsetHeight)
    read()
    const watch = new ResizeObserver(read)
    watch.observe(el)
    return () => watch.disconnect()
  }, [shape, editing])

  const wrote = useRef({ height: '', minHeight: '' })
  useLayoutEffect(() => {
    const el = card.current
    if (!el || el.dataset.sizing !== undefined) return
    const last = wrote.current
    if (height === undefined) {
      if (!held && el.style.height === last.height) el.style.height = ''
      if (!held && el.style.minHeight === last.minHeight) el.style.minHeight = ''
      wrote.current = { height: '', minHeight: '' }
      return
    }
    const next = { height: editing ? '' : `${height}px`, minHeight: editing ? `${height}px` : '' }
    el.style.height = next.height
    el.style.minHeight = next.minHeight
    wrote.current = next
  })

  return { textRef, height }
}
