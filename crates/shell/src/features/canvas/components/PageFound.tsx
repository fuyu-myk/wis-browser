/** A find inside a reader or an extracted page, shown: boxes over the page's text, and the notes' matches marked. */

import { useLayoutEffect, useMemo, useRef, type CSSProperties, type RefObject } from 'react'

import type { SlideLine } from '@/features/canvas/lib/cardDeck'
import type { PageFinds } from '@/features/canvas/lib/deckFind'
import { markBoxes } from '@/features/canvas/lib/deckMarks'
import { MAX_FOUND } from '@/features/canvas/lib/tableFind'
import { revealCell } from '@/features/canvas/lib/tableScroll'
import { foldText, pieceAt, placesIn } from '@/features/canvas/lib/textFind'
import { cx } from '@/lib/cx'

import { widthOf } from '@/features/canvas/components/SlideText'

const share = (n: number) => `${n * 100}%`

interface FoundLayerProps {
  lines: readonly SlideLine[] | undefined
  found: PageFinds
  slide: number
}

/** Boxes over the matches in page `slide`'s text, the current one stronger. */
export function FoundLayer({ lines, found, slide }: FoundLayerProps) {
  const boxes = useMemo(
    () =>
      found.found.flatMap((at) =>
        'mark' in at && at.slide === slide ? markBoxes(lines ?? [], at.mark, widthOf).map((b) => ({ ...b, at })) : [],
      ),
    [lines, found.found, slide],
  )
  if (boxes.length === 0) return null
  return (
    <div className="canvas-found-boxes" aria-hidden>
      {boxes.map((b, i) => (
        <span
          key={i}
          className={cx('canvas-found-box', { 'is-current': b.at === found.current })}
          style={{ left: share(b.x), top: share(b.y), width: share(b.w), height: share(b.h) }}
        />
      ))}
    </div>
  )
}

/** An extracted page's matches, over the part of the card its picture fills. */
interface PageFoundProps {
  lines: readonly SlideLine[]
  image: { w: number; h: number }
  found: PageFinds
}

export function PageFound({ lines, image, found }: PageFoundProps) {
  return (
    <div className="canvas-page-found" style={{ '--ratio': image.w / image.h } as CSSProperties}>
      <div className="canvas-page-frame">
        <FoundLayer lines={lines} found={found} slide={0} />
      </div>
    </div>
  )
}

const BLOCKS = 'p, li, h3, h4, h5, pre, blockquote, th, td'

/** Where `q` lies in notes as shown, a part per block, list item, quote line and table cell, as `notesParts` has it. */
export function notesRanges(root: Element, q: string): Range[] {
  const ranges: Range[] = []
  let nodes: Text[] = []
  let block: Element | null = null
  const flush = () => {
    const starts: number[] = []
    let text = ''
    for (const node of nodes) {
      starts.push(text.length)
      text += node.data
    }
    for (const [start, end] of placesIn(foldText(text), q, MAX_FOUND - ranges.length)) {
      const first = pieceAt(starts, start)
      const last = pieceAt(starts, end - 1)
      const range = document.createRange()
      range.setStart(nodes[first], start - starts[first])
      range.setEnd(nodes[last], end - starts[last])
      ranges.push(range)
    }
    nodes = []
  }
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT)
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (node instanceof HTMLBRElement) flush()
    if (!(node instanceof Text)) continue
    const owner = node.parentElement?.closest(BLOCKS) ?? null
    if (owner !== block) flush()
    block = owner
    nodes.push(node)
  }
  flush()
  return ranges
}

const MARKED = 'canvas-found'
const CURRENT = 'canvas-found-current'
const highlights = (): HighlightRegistry | null =>
  typeof Highlight === 'function' && typeof CSS !== 'undefined' && CSS.highlights ? CSS.highlights : null

/** Scrolls `box` just enough to show `range`, by layout so the canvas zoom does not skew it. */
function reveal(box: HTMLElement, range: Range) {
  const outer = box.getBoundingClientRect()
  const r = range.getBoundingClientRect()
  const scale = box.offsetHeight > 0 ? outer.height / box.offsetHeight : 1
  const y = (r.top - outer.top) / scale - box.clientTop + box.scrollTop
  box.scrollTop = revealCell(box, { x: box.scrollLeft, y, w: 0, h: r.height / scale }).top
}

/**
 * Marks the matches in page `slide`'s notes, shown as `text` (none while edited), the current one
 * stronger, and on each go to one of them scrolls it into view. Without the Custom Highlight API
 * (macOS 14.0 and 14.1) it only scrolls.
 */
export function useNotesFound(
  notes: RefObject<HTMLElement | null>,
  found: PageFinds | undefined,
  slide: number,
  text: string | undefined,
) {
  const went = useRef(found?.seq ?? 0)
  useLayoutEffect(() => {
    if (!found) return
    const { query, current: at, seq } = found
    const box = notes.current
    const any = text !== undefined && found.found.some((f) => 'note' in f && f.slide === slide)
    const root = any ? box?.querySelector('.kb-ai-md') : null
    const ranges = root ? notesRanges(root, query) : []
    const current = at && 'note' in at && at.slide === slide ? at.note : -1
    if (current < 0 || ranges[current]) {
      if (box && ranges[current] && went.current !== seq) reveal(box, ranges[current])
      went.current = seq
    }
    const registry = highlights()
    if (!registry || ranges.length === 0) return
    registry.set(MARKED, new Highlight(...ranges.filter((_, i) => i !== current)))
    if (ranges[current]) registry.set(CURRENT, new Highlight(ranges[current]))
    return () => {
      registry.delete(MARKED)
      registry.delete(CURRENT)
    }
  }, [notes, found, slide, text])
}
