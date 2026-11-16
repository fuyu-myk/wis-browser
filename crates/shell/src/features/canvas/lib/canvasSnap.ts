/** Snapping a moved or resized item to the edges and middles of others. */

import type { Box } from '@/features/canvas/lib/canvas'

/** How near, in screen pixels, a line comes before it snaps. */
export const SNAP_PX = 6

/** 
 * A vertical line at x = `at` (axis `x`) or a horizontal one at y = `at`,
 * running from `from` to `to` along the other axis.
 */
export interface Guide {
  axis: 'x' | 'y'
  at: number
  from: number
  to: number
}

type Axis = Guide['axis']

const SAME = 0.5

const linesOf = (b: Box, axis: Axis) =>
  axis === 'x' ? [b.x, b.x + b.w / 2, b.x + b.w] : [b.y, b.y + b.h / 2, b.y + b.h]

const across = (b: Box, axis: Axis): [number, number] =>
  axis === 'x' ? [b.y, b.y + b.h] : [b.x, b.x + b.w]

/** The smallest shift within reach that puts one of `own` on a target's line. */
function nearest(own: readonly number[], targets: readonly Box[], axis: Axis, reach: number): number {
  let best = 0
  let found = false
  for (const target of targets) {
    for (const line of linesOf(target, axis)) {
      for (const mine of own) {
        const d = line - mine
        if (Math.abs(d) <= reach && (!found || Math.abs(d) < Math.abs(best))) {
          best = d
          found = true
        }
      }
    }
  }
  return best
}

/** A guide for each of `own` that meets a target's line, across every item on it. */
function guidesOf(own: readonly number[], b: Box, targets: readonly Box[], axis: Axis): Guide[] {
  const guides: Guide[] = []
  for (const at of own) {
    if (guides.some((g) => Math.abs(g.at - at) < SAME)) continue
    const on = targets.filter((t) => linesOf(t, axis).some((line) => Math.abs(line - at) < SAME))
    if (on.length === 0) continue
    const spans = [b, ...on].map((item) => across(item, axis))
    guides.push({
      axis,
      at,
      from: Math.min(...spans.map(([from]) => from)),
      to: Math.max(...spans.map(([, to]) => to)),
    })
  }
  return guides
}

/** Shifts `b` so an edge or its middle meets a target's, each way on its own. */
export function snapMove(b: Box, targets: readonly Box[], reach: number): { dx: number; dy: number; guides: Guide[] } {
  const dx = nearest(linesOf(b, 'x'), targets, 'x', reach)
  const dy = nearest(linesOf(b, 'y'), targets, 'y', reach)
  const moved = { ...b, x: b.x + dx, y: b.y + dy }
  return {
    dx,
    dy,
    guides: [...guidesOf(linesOf(moved, 'x'), moved, targets, 'x'), ...guidesOf(linesOf(moved, 'y'), moved, targets, 'y')],
  }
}

/** Grows or shrinks `b` so its right and bottom edges, where `axes` let them, meet a target's line. */
export function snapResize(
  b: Box,
  targets: readonly Box[],
  reach: number,
  axes: { x: boolean; y: boolean },
): { dw: number; dh: number; guides: Guide[] } {
  const dw = axes.x ? nearest([b.x + b.w], targets, 'x', reach) : 0
  const dh = axes.y ? nearest([b.y + b.h], targets, 'y', reach) : 0
  return { dw, dh, guides: edgeGuides({ ...b, w: b.w + dw, h: b.h + dh }, targets, axes) }
}

/** Guides for the right and bottom edges of `b`, as it ends up, where `axes` let them move. */
export function edgeGuides(b: Box, targets: readonly Box[], axes: { x: boolean; y: boolean }): Guide[] {
  return [
    ...(axes.x ? guidesOf([b.x + b.w], b, targets, 'x') : []),
    ...(axes.y ? guidesOf([b.y + b.h], b, targets, 'y') : []),
  ]
}
