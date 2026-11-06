import { flushSync } from 'react-dom'
import { createRoot, type Root } from 'react-dom/client'

import { AiMarkdown } from '@/features/ai/components/AiMarkdown'
import { ShapeText } from '@/features/canvas/components/NoteShape'
import { shapeHeight, type NoteShape } from '@/features/canvas/lib/canvasShapes'

const MAX_KEPT = 256
const ignore = () => undefined

/** Measures notes the way the canvas lays them out: a hidden card renders the
 *  Markdown at the given width inside the layer, for one synchronous pass. */
export function noteMeasurer(): (layer: HTMLElement, text: string, w: number, shape?: NoteShape, h?: number) => number {
  let host: HTMLDivElement | null = null
  let root: Root | null = null
  const kept = new Map<string, number>()
  return (layer, text, w, shape, h = 0) => {
    const key = shape ? `${w}:${shape}:${h}:${text}` : `${w}:${text}`
    const known = kept.get(key)
    if (known !== undefined) return known
    if (!host || !root) {
      host = document.createElement('div')
      host.className = 'canvas-card canvas-measure'
      host.setAttribute('aria-hidden', 'true')
      root = createRoot(host)
    }
    const card = host
    const view = root
    card.style.width = `${w}px`
    if (shape) card.dataset.shape = shape
    else delete card.dataset.shape
    layer.appendChild(card)
    flushSync(() =>
      view.render(shape ? <ShapeText text={text} onOpenLink={ignore} /> : <AiMarkdown text={text} onOpenLink={ignore} />),
    )
    const block = shape ? card.querySelector<HTMLElement>('.canvas-shape-text') : null
    const height = shape ? shapeHeight(shape, block?.offsetHeight ?? 0, h) : card.offsetHeight
    const drawn = card.childElementCount > 0
    card.remove()
    if (!drawn) return height
    const oldest = kept.size >= MAX_KEPT ? kept.keys().next().value : undefined
    if (oldest !== undefined) kept.delete(oldest)
    kept.set(key, height)
    return height
  }
}
