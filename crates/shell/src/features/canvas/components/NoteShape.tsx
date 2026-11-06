import { useLayoutEffect, useRef, useState, type RefObject } from 'react'

import { AiMarkdown } from '@/features/ai/components/AiMarkdown'
import { outline, shapeHeight, type NoteShape } from '@/features/canvas/lib/canvasShapes'

interface ShapeTextProps {
  text: string
  onOpenLink: (href: string) => void
  textRef?: RefObject<HTMLDivElement>
}

/** A shaped note's text, in the block its shape insets (canvas.css). */
export function ShapeText({ text, onOpenLink, textRef }: ShapeTextProps) {
  return (
    <div ref={textRef} className="canvas-shape-text">
      <AiMarkdown text={text} onOpenLink={onOpenLink} />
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

  const wrote = useRef(false)
  useLayoutEffect(() => {
    const el = card.current
    if (!el || el.dataset.sizing !== undefined || (height === undefined && !wrote.current)) return
    wrote.current = height !== undefined
    el.style.height = height === undefined || editing ? '' : `${height}px`
    el.style.minHeight = height !== undefined && editing ? `${height}px` : ''
  })

  return { textRef, height }
}
