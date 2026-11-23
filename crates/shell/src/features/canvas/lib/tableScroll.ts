/** Where a table card's body scrolls to for a key, or to show a found cell. */

import type { Way } from '@/features/canvas/lib/canvasMindMap'
import { TABLE_ROW } from '@/features/canvas/lib/canvasTable'

export type TableKey = Way | 'PageUp' | 'PageDown' | 'Home' | 'End'

export type Scrolled = Pick<
  HTMLElement,
  'scrollTop' | 'scrollLeft' | 'clientWidth' | 'clientHeight' | 'scrollWidth' | 'scrollHeight'
>

export interface ScrollTo {
  top: number
  left: number
}

/** Fractions of a pixel a scroll position may be off a row or column start. */
const SLACK = 0.5

const clamp = (n: number, most: number) => Math.min(Math.max(0, most), Math.max(0, n))

function within(body: Scrolled, top: number, left: number): ScrollTo {
  return {
    top: clamp(top, body.scrollHeight - body.clientHeight),
    left: clamp(left, body.scrollWidth - body.clientWidth),
  }
}

/** The start of the column after or before the one at `left`. */
function columnFrom(widths: readonly number[], left: number, forward: boolean): number {
  const starts = [0]
  for (const w of widths) starts.push(starts[starts.length - 1] + w)
  if (forward) return starts.find((s) => s > left + SLACK) ?? left
  let back = 0
  for (const s of starts) if (s < left - SLACK) back = s
  return back
}

export function keyScroll(widths: readonly number[], body: Scrolled, key: TableKey): ScrollTo {
  const { scrollTop: top, scrollLeft: left } = body
  const page = Math.max(TABLE_ROW, body.clientHeight - TABLE_ROW)
  switch (key) {
    case 'up':
      return within(body, (Math.ceil((top - SLACK) / TABLE_ROW) - 1) * TABLE_ROW, left)
    case 'down':
      return within(body, (Math.floor((top + SLACK) / TABLE_ROW) + 1) * TABLE_ROW, left)
    case 'left':
    case 'right':
      return within(body, top, columnFrom(widths, left, key === 'right'))
    case 'PageUp':
      return within(body, top - page, left)
    case 'PageDown':
      return within(body, top + page, left)
    case 'Home':
      return within(body, 0, left)
    case 'End':
      return within(body, body.scrollHeight, left)
  }
}

/** Where the body scrolls to show a cell's box, centred when any of it was out of view. */
export function revealCell(body: Scrolled, cell: { x: number; y: number; w: number; h: number }): ScrollTo {
  const { scrollTop: top, scrollLeft: left, clientWidth: width, clientHeight: height } = body
  const across = cell.x >= left && cell.x + cell.w <= left + width ? left : cell.x + cell.w / 2 - width / 2
  const down = cell.y >= top && cell.y + cell.h <= top + height ? top : cell.y + cell.h / 2 - height / 2
  return within(body, down, across)
}
