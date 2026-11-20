/** Where an arrow between two boxes runs, and the curve drawn while one is being linked. */

import type { Box, EdgeLook } from '@/features/canvas/lib/canvas'

export const ARROW_LENGTH = 12

interface Point {
  x: number
  y: number
}

interface Ends {
  start: boolean
  end: boolean
}

interface Drawn {
  d: string
  mid: Point
}

/**
 * A curve leaving `start` along `out` and arriving at `tip` from roughly
 * `into`, leaning toward `start` so the head turns with it. Each end with a
 * head stops one head-length short, aimed so the head's tip lands on the
 * point.
 */
function curve(start: Point, out: Point, tip: Point, into: Point, reach: number, heads: Ends): Drawn {
  const apart = Math.hypot(tip.x - start.x, tip.y - start.y)
  const room = heads.start ? apart / 2 : apart
  const lead = heads.start ? Math.min(ARROW_LENGTH, room) : 0
  const from = { x: start.x + out.x * lead, y: start.y + out.y * lead }
  const c1 = { x: start.x + out.x * reach, y: start.y + out.y * reach }
  const c2 = {
    x: tip.x + into.x * reach * 0.6 + (start.x - tip.x) * 0.2,
    y: tip.y + into.y * reach * 0.6 + (start.y - tip.y) * 0.2,
  }
  let ux = tip.x - c2.x
  let uy = tip.y - c2.y
  if (ux === 0 && uy === 0) {
    ux = tip.x - start.x
    uy = tip.y - start.y
  }
  const length = Math.hypot(ux, uy) || 1
  const back = heads.end ? Math.min(ARROW_LENGTH, room) / length : 0
  const p2 = { x: c2.x - ux * back, y: c2.y - uy * back }
  const p3 = { x: tip.x - ux * back, y: tip.y - uy * back }
  return {
    d: `M${from.x},${from.y} C${c1.x},${c1.y} ${p2.x},${p2.y} ${p3.x},${p3.y}`,
    mid: { x: (from.x + 3 * c1.x + 3 * p2.x + p3.x) / 8, y: (from.y + 3 * c1.y + 3 * p2.y + p3.y) / 8 },
  }
}

function line(start: Point, tip: Point, heads: Ends): Drawn {
  const apart = Math.hypot(tip.x - start.x, tip.y - start.y)
  const ux = apart === 0 ? 0 : (tip.x - start.x) / apart
  const uy = apart === 0 ? 0 : (tip.y - start.y) / apart
  const room = heads.start ? apart / 2 : apart
  const lead = heads.start ? Math.min(ARROW_LENGTH, room) : 0
  const back = heads.end ? Math.min(ARROW_LENGTH, room) : 0
  return {
    d: `M${start.x + ux * lead},${start.y + uy * lead} L${tip.x - ux * back},${tip.y - uy * back}`,
    mid: { x: (start.x + tip.x) / 2, y: (start.y + tip.y) / 2 },
  }
}

/** 
 * Between the middles of the sides of `a` and `b` that face each other,
 * with the point a label sits on.
 */
export function edgeGeometry(
  a: Box,
  b: Box,
  look: EdgeLook = {},
): { x1: number; y1: number; x2: number; y2: number; d: string; mid: Point } {
  const dx = b.x + b.w / 2 - (a.x + a.w / 2)
  const dy = b.y + b.h / 2 - (a.y + a.h / 2)
  const across = Math.abs(dx) >= Math.abs(dy)
  const s = (across ? dx : dy) < 0 ? -1 : 1
  const lean = (box: Box) => (box.slant ?? 0) / 2
  const start = across
    ? { x: s > 0 ? a.x + a.w - lean(a) : a.x + lean(a), y: a.y + a.h / 2 }
    : { x: a.x + a.w / 2, y: s > 0 ? a.y + a.h : a.y }
  const tip = across
    ? { x: s > 0 ? b.x + lean(b) : b.x + b.w - lean(b), y: b.y + b.h / 2 }
    : { x: b.x + b.w / 2, y: s > 0 ? b.y : b.y + b.h }
  const out = across ? { x: s, y: 0 } : { x: 0, y: s }
  const into = { x: -out.x, y: -out.y }
  const reach = Math.max(40, Math.abs(across ? tip.x - start.x : tip.y - start.y) / 2)
  const heads = { start: look.heads === 'both', end: look.heads !== 'none' }
  const drawn = look.shape === 'straight' ? line(start, tip, heads) : curve(start, out, tip, into, reach, heads)
  return { x1: start.x, y1: start.y, x2: tip.x, y2: tip.y, ...drawn }
}

/** The link being drawn from a side's middle to the pointer. */
export function pointerArrow(start: Point, out: Point, tip: Point): string {
  const dist = Math.hypot(tip.x - start.x, tip.y - start.y)
  const into = dist === 0 ? { x: 0, y: 0 } : { x: (start.x - tip.x) / dist, y: (start.y - tip.y) / dist }
  return curve(start, out, tip, into, Math.max(40, dist / 2), { start: false, end: true }).d
}
