/** Snapping a moved or resized item to the edges and middles of others, and
 *  a moved one to the spacing of the items in line with it. */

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

/** An even gap along `axis` from `from` to `to`, shown from `lo` to `hi` across it. */
export interface Gap {
  axis: Axis
  from: number
  to: number
  lo: number
  hi: number
}

/** How thick, in canvas units, a gap between items that share no extent is shown. */
const THIN = 4

const SAME = 0.5

const linesOf = (b: Box, axis: Axis) =>
  axis === 'x' ? [b.x, b.x + b.w / 2, b.x + b.w] : [b.y, b.y + b.h / 2, b.y + b.h]

const across = (b: Box, axis: Axis): [number, number] =>
  axis === 'x' ? [b.y, b.y + b.h] : [b.x, b.x + b.w]

const startOf = (b: Box, axis: Axis) => (axis === 'x' ? b.x : b.y)
const sizeOf = (b: Box, axis: Axis) => (axis === 'x' ? b.w : b.h)
const endOf = (b: Box, axis: Axis) => startOf(b, axis) + sizeOf(b, axis)

/** The smallest shift within reach that puts one of `own` on a target's
 *  line, or is one of the `extra` shifts. */
function nearest(own: readonly number[], targets: readonly Box[], axis: Axis, reach: number, extra: readonly number[] = []): number {
  const shifts = [...targets.flatMap((t) => linesOf(t, axis).flatMap((line) => own.map((mine) => line - mine))), ...extra]
  let best = 0
  let found = false
  for (const d of shifts) {
    if (Math.abs(d) <= reach && (!found || Math.abs(d) < Math.abs(best))) {
      best = d
      found = true
    }
  }
  return best
}

interface Spacing {
  a: Box
  b: Box
  size: number
}

interface Around {
  /** The targets sharing some of the box's extent across the axis. */
  row: Box[]
  before?: Box
  after?: Box
  /** The gaps between the row's items clear of the box, in order. */
  gaps: Spacing[]
}

/** Gaps measured from the furthest edge so far. */
function gapsIn(line: readonly Box[], axis: Axis): Spacing[] {
  const gaps: Spacing[] = []
  let reached: Box | undefined
  for (const item of line) {
    if (reached) {
      const size = startOf(item, axis) - endOf(reached, axis)
      if (size > 0) gaps.push({ a: reached, b: item, size })
    }
    if (!reached || endOf(item, axis) > endOf(reached, axis)) reached = item
  }
  return gaps
}

/**
 * What is in line with `b` along `axis`; items it overlaps, such as a frame
 * it sits in, are neither its neighbours nor part of the gaps.
 */
function around(b: Box, targets: readonly Box[], axis: Axis): Around {
  const [lo, hi] = across(b, axis)
  const row = targets.filter((t) => {
    const [from, to] = across(t, axis)
    return from < hi && lo < to
  })
  const clear = row
    .filter((t) => endOf(t, axis) <= startOf(b, axis) || startOf(t, axis) >= endOf(b, axis))
    .sort((p, q) => startOf(p, axis) - startOf(q, axis))
  const before = clear
    .filter((t) => endOf(t, axis) <= startOf(b, axis))
    .reduce<Box | undefined>((best, t) => (!best || endOf(t, axis) > endOf(best, axis) ? t : best), undefined)
  const after = clear.find((t) => startOf(t, axis) >= endOf(b, axis))
  return { row, before, after, gaps: gapsIn(clear, axis) }
}

/** Shifts centre `b` between its neighbours or repeat a gap of its row. */
function spacingShifts(b: Box, targets: readonly Box[], axis: Axis): number[] {
  const { row, before, after, gaps } = around(b, targets, axis)
  const size = sizeOf(b, axis)
  const spots: number[] = []
  if (before && after) spots.push((endOf(before, axis) + startOf(after, axis) - size) / 2)
  for (const { size: gap } of gaps) {
    if (before) spots.push(endOf(before, axis) + gap)
    if (after) spots.push(startOf(after, axis) - gap - size)
  }
  const free = (spot: number) =>
    row.every((t) => {
      const [from, to] = [startOf(t, axis), endOf(t, axis)]
      return !(from < spot + size && spot < to) || (from <= spot && spot + size <= to)
    })
  return spots.filter(free).map((spot) => spot - startOf(b, axis))
}

const alike = (x: number, y: number) => Math.abs(x - y) < SAME

/** The unbroken run of gaps of `size` leading away from `item`. */
function runOf(gaps: readonly Spacing[], item: Box, size: number, way: 1 | -1): Spacing[] {
  let i = way === 1 ? gaps.findIndex((g) => g.a === item) : -1
  if (way === -1) gaps.forEach((g, at) => (g.b === item ? (i = at) : undefined))
  const run: Spacing[] = []
  while (i >= 0 && i < gaps.length && alike(gaps[i].size, size)) {
    run.push(gaps[i])
    i += way
  }
  return run
}

function markOf({ a, b }: Spacing, axis: Axis): Gap {
  const [a0, a1] = across(a, axis)
  const [b0, b1] = across(b, axis)
  const [lo, hi] = [Math.max(a0, b0), Math.min(a1, b1)]
  const mid = (a0 + a1 + b0 + b1) / 4
  const shared = lo < hi ? { lo, hi } : { lo: mid - THIN / 2, hi: mid + THIN / 2 }
  return { axis, from: endOf(a, axis), to: startOf(b, axis), ...shared }
}

/**
 * `b`'s gaps to its neighbours that match each other or the run of gaps
 * next to them, with that run.
 */
function gapMarks(b: Box, targets: readonly Box[], axis: Axis): Gap[] {
  const { before, after, gaps } = around(b, targets, axis)
  const back = before && { a: before, b, size: startOf(b, axis) - endOf(before, axis) }
  const on = after && { a: b, b: after, size: startOf(after, axis) - endOf(b, axis) }
  const twins = !!back && !!on && back.size > 0 && alike(back.size, on.size)
  const marked: Spacing[] = []
  for (const [own, item, way] of [
    [back, before, -1],
    [on, after, 1],
  ] as const) {
    if (!own || !item || own.size <= 0) continue
    const run = runOf(gaps, item, own.size, way)
    if (run.length > 0 || twins) marked.push(own, ...run)
  }
  return marked.map((g) => markOf(g, axis))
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

/** Shifts `b` so an edge or its middle meets a target's, or its gaps match
 *  those of the items in line with it, each way on its own. */
export function snapMove(
  b: Box,
  targets: readonly Box[],
  reach: number,
): { dx: number; dy: number; guides: Guide[]; gaps: Gap[] } {
  const dx = nearest(linesOf(b, 'x'), targets, 'x', reach, spacingShifts(b, targets, 'x'))
  const dy = nearest(linesOf(b, 'y'), targets, 'y', reach, spacingShifts(b, targets, 'y'))
  const moved = { ...b, x: b.x + dx, y: b.y + dy }
  return {
    dx,
    dy,
    guides: [...guidesOf(linesOf(moved, 'x'), moved, targets, 'x'), ...guidesOf(linesOf(moved, 'y'), moved, targets, 'y')],
    gaps: [...gapMarks(moved, targets, 'x'), ...gapMarks(moved, targets, 'y')],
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
