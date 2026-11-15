/** The workspace picker's scrolling strip of icons. */

export interface StripEdges {
  atStart: boolean
  atEnd: boolean
}

/** Browsers round scroll offsets. */
const SLACK = 1

export function stripEdges(
  scrollLeft: number,
  scrollWidth: number,
  clientWidth: number,
): StripEdges {
  return {
    atStart: scrollLeft <= SLACK,
    atEnd: scrollLeft + clientWidth >= scrollWidth - SLACK,
  }
}

export function pageStep(clientWidth: number, itemStep: number): number {
  return Math.max(itemStep, clientWidth - itemStep)
}

/**
 * The scroll change that brings an item fully into view, clear of an `inset`
 * at each edge, 0 when it already is. Rounded outwards.
 */
export function revealDelta(
  viewStart: number,
  viewEnd: number,
  itemStart: number,
  itemEnd: number,
  inset = 0,
): number {
  const start = viewStart + inset
  const end = viewEnd - inset
  if (itemStart < start) return -Math.ceil(start - itemStart)
  if (itemEnd > end) return Math.ceil(itemEnd - end)
  return 0
}
