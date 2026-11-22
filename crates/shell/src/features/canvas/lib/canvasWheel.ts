/** Card parts that scroll sideways: a note's fenced code and tables, a table card's cells, chips, stats and sheet tabs. */
export const SIDE_SCROLLERS =
  '.kb-ai-md-pre, .kb-ai-md-tablewrap, .canvas-table-body, .canvas-table-chips, .canvas-table-stats, .canvas-table-tabs'
/** Card parts that scroll up and down: a deck's slide list and notes, a table card's cells. */
export const COLUMN_SCROLLERS = '.canvas-deck-list, .canvas-deck-notes, .canvas-table-body'
/** Of those, the parts one gesture scrolls both ways. */
export const GRID_SCROLLERS = '.canvas-table-body'

export const GESTURE_GAP_MS = 200

export interface SideScroll {
  left: number
  /** How far the block can scroll: scroll width less client width. */
  room: number
}

/** Whether a swipe starting over a block scrolls it rather than the canvas. */
export function scrollsBlock(dx: number, dy: number, at: SideScroll): boolean {
  if (Math.abs(dx) <= Math.abs(dy)) return false
  return dx > 0 ? at.left + 1 < at.room : at.left >= 1
}

/** Where a sideways step leaves a block, kept fractional. */
export function scrolledTo(at: SideScroll, dx: number, zoom: number): number {
  return Math.min(at.room, Math.max(0, at.left + dx / zoom))
}

/** Holds one target for a whole gesture, the way a page latches a scroller:
 *  `pick` runs only on a gesture's first event. */
export function gestureLatch<T>(
  gapMs: number = GESTURE_GAP_MS,
): (now: number, pick: () => T | null) => T | null {
  let target: T | null = null
  let last = -Infinity
  return (now, pick) => {
    if (now - last > gapMs) target = pick()
    last = now
    return target
  }
}
