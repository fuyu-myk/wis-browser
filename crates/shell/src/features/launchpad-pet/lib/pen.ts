/**
 * Drawing a figure: each part is filled in an id colour for its role, so the
 * sampler can tell parts apart after the canvas has antialiased their edges.
 * One unit is one cell.
 */

import type { Role } from '@/features/launchpad-pet/lib/coats'

export type Pt = readonly [number, number]
export type Curve = readonly [Pt, Pt, Pt, Pt]

export interface Decal {
  x: number
  y: number
  role: Role
  state: 'open' | 'closed' | 'wide' | 'dot'
}

export const TAU = Math.PI * 2
const ROLES: readonly Role[] = ['a', 'b', 'c', 'e', 'f', 'h', 'k', 'm', 'n', 'p', 'r', 's', 't', 'w']

function idOf(role: Role): readonly [number, number, number] {
  const i = ROLES.indexOf(role) + 1
  return [(i * 37 + 11) % 256, (i * 91 + 7) % 256, (i * 53 + 101) % 256]
}
const ID_CSS = new Map(ROLES.map((r) => [r, `rgb(${idOf(r).join(',')})`]))
/** The role a sampled pixel's colour belongs to, keyed by its packed rgb. */
export const ROLE_OF_ID = new Map(ROLES.map((r) => { const [R, G, B] = idOf(r); return [(R << 16) | (G << 8) | B, r] }))

export interface Pen {
  ell(role: Role, x: number, y: number, rx: number, ry: number, rot?: number): void
  cap(role: Role, x1: number, y1: number, x2: number, y2: number, w: number): void
  poly(role: Role, pts: readonly Pt[]): void
  curve(role: Role, c: Curve, w: number): void
  arc(role: Role, x: number, y: number, r: number, a0: number, a1: number, w: number): void
  clipEll(x: number, y: number, rx: number, ry: number, rot: number, draw: () => void): void
}

export function pen(g: CanvasRenderingContext2D): Pen {
  const css = (role: Role) => ID_CSS.get(role) ?? 'transparent'
  const stroke = (role: Role, w: number) => {
    g.strokeStyle = css(role)
    g.lineWidth = w
    g.lineCap = 'round'
    g.beginPath()
  }
  return {
    ell(role, x, y, rx, ry, rot = 0) {
      g.fillStyle = css(role)
      g.beginPath()
      g.ellipse(x, y, Math.max(0.01, rx), Math.max(0.01, ry), rot, 0, TAU)
      g.fill()
    },
    cap(role, x1, y1, x2, y2, w) { stroke(role, w); g.moveTo(x1, y1); g.lineTo(x2, y2); g.stroke() },
    poly(role, pts) {
      g.fillStyle = css(role); g.beginPath(); g.moveTo(pts[0][0], pts[0][1])
      for (const p of pts.slice(1)) g.lineTo(p[0], p[1])
      g.closePath(); g.fill()
    },
    curve(role, c, w) {
      stroke(role, w)
      g.moveTo(c[0][0], c[0][1])
      g.bezierCurveTo(c[1][0], c[1][1], c[2][0], c[2][1], c[3][0], c[3][1])
      g.stroke()
    },
    arc(role, x, y, r, a0, a1, w) { stroke(role, w); g.arc(x, y, r, a0, a1); g.stroke() },
    clipEll(x, y, rx, ry, rot, draw) {
      g.save(); g.beginPath(); g.ellipse(x, y, rx, ry, rot, 0, TAU); g.clip(); draw(); g.restore()
    },
  }
}

/** The point at `t` along a cubic curve. */
export function bez(c: Curve, t: number): Pt {
  const u = 1 - t
  const at = (i: 0 | 1) => u * u * u * c[0][i] + 3 * u * u * t * c[1][i] + 3 * u * t * t * c[2][i] + t * t * t * c[3][i]
  return [at(0), at(1)]
}

/** A short stroke across the curve at `t`, for rings and tips. */
export function band(p: Pen, role: Role, c: Curve, from: number, to: number, w: number): void {
  const a = bez(c, from), b = bez(c, to)
  p.cap(role, a[0], a[1], b[0], b[1], w)
}
