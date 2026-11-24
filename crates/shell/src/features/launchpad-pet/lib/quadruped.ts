/** Cats, dogs and foxes, side on and facing right, in a 32 by 24 cell box. */

import type { Pose } from '@/features/launchpad-pet/lib/behaviour'
import type { EarKind, Shape, TailKind } from '@/features/launchpad-pet/lib/coats'
import { band, bez, TAU, type Curve, type Decal, type Pen, type Pt } from '@/features/launchpad-pet/lib/pen'

type Quad = 'cat' | 'dog' | 'fox'
type Box4 = readonly [number, number, number, number]

export interface Figure {
  body: Box4
  head: Box4
  /** Offset from the head and radii: `[dx, dy, rx, ry]`. */
  muzzle: Box4
  ear: { kind: EarKind; h: number; w: number; tip: boolean }
  legW: number
  tail: TailKind
  tailW: number
  fluff: number
  pattern?: Shape['pattern']
  points: boolean
  marks?: Shape['marks']
}

const BASE: Readonly<Record<Quad, Omit<Figure, 'tailW' | 'points'>>> = {
  cat: {
    body: [14, 15.2, 8.2, 4.1], head: [24.4, 9.8, 4.0, 3.6], muzzle: [2.7, 1.3, 1.6, 1.2],
    ear: { kind: 'point', h: 3.3, w: 2.8, tip: false }, legW: 2.0, tail: 'up', fluff: 0,
  },
  dog: {
    body: [13.6, 14.4, 8.4, 4.4], head: [24.2, 8.8, 3.8, 3.5], muzzle: [3.0, 1.5, 2.3, 1.6],
    ear: { kind: 'flop', h: 0, w: 0, tip: false }, legW: 2.2, tail: 'up', fluff: 0,
  },
  fox: {
    body: [14.6, 15.2, 8.0, 3.9], head: [24.6, 9.8, 3.7, 3.3], muzzle: [3.2, 1.4, 2.4, 1.1],
    ear: { kind: 'point', h: 4.0, w: 3.0, tip: true }, legW: 1.8, tail: 'brush', fluff: 0,
  },
}
/** The ground line. */
const GY = 23.6

/** A breed's figure: its animal's, with the breed's shape laid over, legs lengthened by moving the body. */
export function figureOf(animal: Quad, shape: Shape): Figure {
  const base = BASE[animal]
  const body: [number, number, number, number] = [...base.body]
  const head: [number, number, number, number] = [...(shape.head ?? base.head)]
  if (shape.body) { body[0] = shape.body[0]; body[2] = shape.body[2]; body[3] = shape.body[3] }
  const legScale = shape.legScale ?? 1
  if (legScale !== 1) {
    const dy = (GY - (body[1] + body[3] * 0.3)) * (1 - legScale)
    body[1] += dy; head[1] += dy
  }
  return {
    ...base, body, head,
    ear: { ...base.ear, ...shape.ear },
    tail: shape.tail ?? base.tail,
    tailW: shape.tailW ?? 1.7,
    fluff: shape.fluff ?? base.fluff,
    pattern: shape.pattern,
    points: shape.points ?? false,
    marks: shape.marks,
  }
}

interface Leg { far: boolean; front: boolean; a: number; lift: number }
interface Motion { body: Box4; head: Pt; legs: Leg[]; eyes: Decal['state']; earTilt: number; arch: boolean; puff: number }

function motion(F: Figure, pose: Pose, phase: number): Motion {
  let [bx, by, rx, ry] = F.body
  let [hx, hy] = F.head
  ry += F.fluff * 0.6; rx += F.fluff * 0.3
  const leg = (far: boolean, front: boolean, a: number, lift = 0): Leg => ({ far, front, a, lift })
  if (pose === 'run') {
    const s = Math.cos(phase * TAU), up = Math.max(0, s)
    rx *= 1.07; by += 0.2 - 0.9 * up; hx += 0.9; hy += 1.1 - 0.9 * up
    const legs = [
      leg(true, true, 0.15 + 0.72 * s), leg(true, false, -0.15 - 0.72 * s),
      leg(false, false, -0.32 - 0.72 * s), leg(false, true, 0.32 + 0.72 * s),
    ]
    return { body: [bx, by, rx, ry], head: [hx, hy], legs, eyes: 'open', earTilt: -0.35, arch: false, puff: 1 }
  }
  if (pose === 'startle') {
    const legs = [leg(true, true, 0.1), leg(true, false, -0.12), leg(false, false, -0.2), leg(false, true, 0.2)]
    const body: Box4 = [bx, by - 3, rx, ry]
    return { body, head: [hx + 0.3, hy - 3.4], legs, eyes: 'wide', earTilt: 0, arch: true, puff: 1.7 }
  }
  const s = Math.sin(phase * TAU), c = Math.cos(phase * TAU), bob = 0.35 * Math.abs(c), A = 0.36
  const legs = [
    leg(true, true, -A * s, Math.max(0, -c) * 0.8), leg(true, false, A * s * 0.9, Math.max(0, c) * 0.8),
    leg(false, false, -A * s * 0.9, Math.max(0, -c) * 0.8), leg(false, true, A * s, Math.max(0, c) * 0.8),
  ]
  const body: Box4 = [bx, by - bob, rx, ry]
  return { body, head: [hx, hy - bob * 0.7], legs, eyes: 'open', earTilt: 0, arch: false, puff: 1 }
}

export function drawQuad(p: Pen, F: Figure, pose: Pose, phase: number): Decal[] {
  if (pose === 'sit' || pose === 'blink') return drawSit(p, F, pose === 'blink')
  if (pose === 'nap') return drawNap(p, F, phase)
  const m = motion(F, pose, phase)
  const [bx, by, rx, ry] = m.body, [hx, hy] = m.head
  const jy = by + ry * 0.3
  const drawLeg = (l: Leg) => {
    const x = bx + (l.front ? rx * 0.62 : -rx * 0.68) + (l.far ? 0.9 : 0), len = GY - jy - l.lift
    const ex = x + Math.sin(l.a) * len, ey = jy + Math.cos(l.a) * len
    p.cap(l.far ? 'c' : 'a', x, jy, ex, ey, F.legW)
    if (!l.far) p.cap('f', x + (ex - x) * 0.7, jy + (ey - jy) * 0.7, ex, ey, F.legW)
  }
  m.legs.filter((l) => l.far).forEach(drawLeg)
  drawTail(p, F, pose, phase, m)
  p.ell('a', bx, by, rx, ry)
  if (m.arch) p.ell('a', bx - 0.8, by - ry * 0.75, rx * 0.62, ry * 0.8)
  p.clipEll(bx, by, rx, ry, 0, () => {
    p.ell('b', bx + rx * 0.15, by + ry * 0.95, rx * 0.8, ry * 0.5)
    p.ell('b', bx + rx * 0.82, by + ry * 0.35, rx * 0.3, ry * 0.75)
    if (F.pattern === 'stripes') {
      for (const dx of [-5.4, -2.6, 0.2, 3]) p.cap('s', bx + dx, by - ry - 1, bx + dx - 0.6, by - ry * 0.15, 0.95)
    }
    if (F.pattern === 'spots') for (const [dx, dy, r] of SPOTS) p.ell('s', bx + dx, by + dy, r, r * 0.85)
    if (F.marks === 'doberman') {
      p.ell('k', bx + rx * 0.86, by + ry * 0.1, 0.9, 0.8)
      p.ell('k', bx + rx * 0.74, by + ry * 0.5, 0.8, 0.7)
    }
  })
  m.legs.filter((l) => !l.far).forEach(drawLeg)
  const hry = F.head[3] + F.fluff * 0.2
  p.cap('a', bx + rx * 0.55, by - ry * 0.25, hx - 0.6, hy + 0.8, hry * 1.55)
  p.cap('b', bx + rx * 0.8, by + ry * 0.15, hx + 0.2, hy + hry * 0.75, 1.6)
  return drawHead(p, F, hx, hy, m.eyes, m.earTilt, 1)
}
const SPOTS = [[-4.5, -1.5, 1.2], [-1, -2.6, 0.9], [2.4, -1.2, 1.1], [-2.6, 1.2, 0.8], [4.6, -2.4, 0.7]] as const
const NAP_SPOTS = [[-5, -1, 1.1], [-1.5, -1.8, 0.9], [2.5, -0.8, 1]] as const

function drawTail(p: Pen, F: Figure, pose: Pose, phase: number, m: Motion): void {
  const [bx, by, rx, ry] = m.body
  const root: Pt = [bx - rx * 0.88, by - ry * 0.25]
  if (F.tail === 'none') { p.ell('b', bx - rx * 0.92, by - ry * 0.1, 1.6, 1.8); return }
  if (F.tail === 'stub') { p.cap('t', root[0], root[1], root[0] - 1.4, root[1] - 2.2, 1.6); return }
  if (F.tail === 'curl') {
    const cx = bx - rx * 0.55, cy = by - ry - 1.4
    p.arc('t', cx, cy, 1.9, 0.15 * Math.PI, 1.95 * Math.PI, 1.7)
    p.arc('b', cx, cy + 0.2, 1.4, 0.3 * Math.PI, 0.85 * Math.PI, 0.7)
    return
  }
  const [x, y] = root
  let c: Curve
  if (pose === 'startle') c = [root, [x - 1.2, y - 3], [x - 1.6, y - 7], [x - 0.6, y - 10.5]]
  else if (pose === 'run') c = [root, [x - 3, y - 0.6], [x - 5.5, y - 1], [x - 8.5, y - 1.6]]
  else if (F.tail === 'up') {
    const sway = Math.sin(phase * TAU) * 0.6
    c = [root, [x - 2.8, y - 0.4], [x - 3.4 + sway, y - 6.5], [x - 1.4 + sway, y - 9.6]]
  }
  else c = [root, [x - 3, y + 0.4], [x - 5.5, y + 2.4], [x - 8.2, y + 2.6]]
  const puff = Math.min(1.2, m.puff)
  const w = F.tail === 'brush' ? 3.6 * puff : F.tail === 'thick' ? 3.4 * puff : F.tailW * m.puff
  p.curve('t', c, w)
  tailMarks(p, F, c, w, [0.38, 0.6, 0.8])
  if (F.pattern === 'stripes' && F.tail === 'up') {
    for (const t of [0.45, 0.7, 0.92]) band(p, 's', c, t - 0.035, t + 0.035, w * 1.05)
  }
}

function tailMarks(p: Pen, F: Figure, c: Curve, w: number, rings: readonly number[]): void {
  if (F.tail === 'brush') band(p, 'b', c, 0.82, 1, w * 0.95)
  if (F.tail === 'thick') {
    for (const t of rings) band(p, 's', c, t - 0.03, t + 0.03, w * 1.02)
    band(p, 's', c, 0.9, 1, w)
  }
}

function drawHead(p: Pen, F: Figure, hx: number, hy: number, eyes: Decal['state'], tilt: number, scale: number): Decal[] {
  const hrx = (F.head[2] + F.fluff * 0.35) * scale, hry = (F.head[3] + F.fluff * 0.2) * scale
  const E = F.ear
  if (E.kind === 'point') ear(p, 'c', hx - 1.5, hy - hry * 0.62, E.h * 0.92, E.w * 0.9, -0.12 + tilt, false, E.tip)
  p.ell('a', hx, hy, hrx, hry)
  if (E.kind === 'round') {
    p.ell('r', hx - 1.6, hy - hry * 0.8, 1.4, 0.95)
    p.ell('p', hx - 1.6, hy - hry * 0.7, 0.7, 0.45)
  }
  const [mdx, mdy, mrx, mry] = F.muzzle
  if (F.points) p.ell('m', hx + mdx * 0.55, hy + mdy * 0.4, mrx * 1.5, mry * 1.6)
  p.ell('m', hx + mdx, hy + mdy, mrx, mry)
  if (F.marks === 'urajiro') p.ell('b', hx + 0.6, hy + hry * 0.55, hrx * 0.62, hry * 0.42)
  if (F.marks === 'tan') {
    p.ell('k', hx + 0.8, hy + hry * 0.55, hrx * 0.5, hry * 0.36)
    p.ell('m', hx + mdx, hy + mdy, mrx, mry)
  }
  if (F.pattern === 'stripes') {
    p.cap('s', hx - 0.6, hy - hry + 0.2, hx - 0.4, hy - hry * 0.35, 0.8)
    p.cap('s', hx + 0.9, hy - hry + 0.3, hx + 0.9, hy - hry * 0.4, 0.8)
  }
  if (F.marks === 'pallas') {
    p.cap('s', hx + 0.4, hy + 0.3, hx + 2.2, hy + 1.1, 0.7)
    p.cap('s', hx - 0.6, hy + 0.9, hx + 1.4, hy + 1.9, 0.7)
  }
  if (E.kind === 'point') ear(p, 'r', hx + 0.9, hy - hry * 0.7, E.h, E.w, 0.08 + tilt, true, E.tip)
  if (E.kind === 'flop') p.ell('r', hx - 1.1, hy + 0.6, 1.6, 3.0, 0.32 + tilt * 0.5)
  const ex = hx + hrx * 0.38, ey = hy - hry * 0.18
  const decals: Decal[] = [{ x: ex, y: ey, role: 'e', state: eyes }]
  if (F.marks === 'tan' || F.marks === 'doberman') decals.push({ x: ex - 0.4, y: ey - 1.6, role: 'k', state: 'dot' })
  decals.push({ x: hx + mdx + mrx * 0.85, y: hy + mdy - mry * 0.55, role: 'n', state: 'dot' })
  return decals
}

function ear(
  p: Pen, role: 'r' | 'c', x: number, y: number, h: number, w: number, tilt: number, near: boolean, tip: boolean,
): void {
  const ax = x + Math.sin(tilt) * h, ay = y - Math.cos(tilt) * h
  p.poly(role, [[x - w / 2, y + 0.6], [x + w / 2, y + 0.6], [ax, ay]])
  if (near) p.poly('p', [[x - w / 4, y + 0.3], [x + w / 4, y + 0.3], [x + (ax - x) * 0.62, y + (ay - y) * 0.62]])
  const tx = x + (ax - x) * 0.7, ty = y + (ay - y) * 0.7
  if (tip) p.poly('c', [[tx - w * 0.16, ty], [tx + w * 0.16, ty], [ax, ay]])
}

const longTail = (F: Figure) => F.tail === 'up' || F.tail === 'brush' || F.tail === 'thick'
const restTailWidth = (F: Figure, brush: number) => (F.tail === 'brush' ? brush : F.tail === 'thick' ? 3.2 : F.tailW)

function drawNap(p: Pen, F: Figure, phase: number): Decal[] {
  const breathe = Math.sin(phase * TAU) * 0.25
  const cx = F.body[0] - 1.2, cy = GY - 3.5 - breathe / 2, rx = 10 + F.fluff * 0.4, ry = 3.5 + breathe + F.fluff * 0.4
  p.ell('a', cx, cy, rx, ry)
  p.clipEll(cx, cy, rx, ry, 0, () => {
    if (F.pattern === 'stripes') {
      for (const dx of [-6, -3, 0, 3]) p.cap('s', cx + dx, cy - ry - 1, cx + dx - 0.5, cy - ry * 0.2, 0.95)
    }
    if (F.pattern === 'spots') {
      for (const [dx, dy, r] of NAP_SPOTS) p.ell('s', cx + dx, cy + dy, r, r * 0.85)
    }
  })
  if (longTail(F)) {
    const c: Curve = [[cx - rx + 0.8, cy + 0.5], [cx - rx - 1.2, cy + 3.4], [cx - 2, cy + 3.9], [cx + 5.4, cy + 2.6]]
    const w = restTailWidth(F, 3.2)
    p.curve('t', c, w)
    tailMarks(p, F, c, w, [])
  }
  if (F.tail === 'curl') p.arc('t', cx - rx * 0.6, cy - ry - 0.6, 1.6, 0.15 * Math.PI, 1.95 * Math.PI, 1.5)
  p.ell('f', cx + rx - 0.6, GY - 0.9, 2.2, 0.9)
  return drawHead(p, F, cx + rx - 2.4, GY - 3.8, 'closed', -0.25, 0.94)
}

function drawSit(p: Pen, F: Figure, blink: boolean): Decal[] {
  const bx = F.body[0], f = F.fluff
  if (longTail(F)) {
    const c: Curve = [[bx - 6, GY - 2.4], [bx - 8.8, GY + 0.3], [bx - 2, GY + 0.7], [bx + 2.8, GY - 0.7]]
    const w = restTailWidth(F, 3.3)
    p.curve('t', c, w)
    tailMarks(p, F, c, w, [0.4, 0.62])
    if (F.pattern === 'stripes') for (const t of [0.35, 0.6, 0.85]) band(p, 's', c, t - 0.04, t + 0.04, w)
  }
  p.cap('c', bx + 2.8, GY - 7.6, bx + 2.9, GY - 0.9, F.legW)
  const haunch: Box4 = [bx - 1.8, GY - 4.4, 4.8 + f * 0.4, 4.4 + f * 0.3]
  const chest: Box4 = [bx + 1.7, GY - 8.8, 3.5 + f * 0.4, 5.9 + f * 0.3]
  p.ell('a', ...haunch)
  p.ell('a', ...chest, 0.16)
  p.clipEll(...chest, 0.16, () => {
    p.ell('b', bx + 4, GY - 9.2, 1.8, 5, 0.16)
    if (F.pattern === 'stripes') {
      for (const dy of [-11, -8.4, -5.8]) p.cap('s', bx - 2.6, GY + dy, bx - 0.4, GY + dy + 0.6, 0.9)
    }
    if (F.pattern === 'spots') { p.ell('s', bx - 0.4, GY - 10, 1, 0.85); p.ell('s', bx + 0.6, GY - 6.4, 0.8, 0.68) }
    if (F.marks === 'doberman') { p.ell('k', bx + 4.2, GY - 11, 0.9, 0.8); p.ell('k', bx + 4.6, GY - 8.6, 0.8, 0.7) }
  })
  p.clipEll(...haunch, 0, () => {
    if (F.pattern === 'stripes') for (const dx of [-5, -2.4]) p.cap('s', bx + dx, GY - 10, bx + dx + 1.4, GY - 4, 0.9)
    if (F.pattern === 'spots') p.ell('s', bx - 3.4, GY - 5.6, 1.2, 1)
  })
  p.cap('a', bx + 4.1, GY - 7.6, bx + 4.3, GY - 0.9, F.legW)
  p.cap('f', bx + 4.2, GY - 2.6, bx + 4.3, GY - 0.9, F.legW)
  p.ell('f', bx + 0.8, GY - 0.8, 2, 0.85)
  const hx = bx + 3.7, hy = GY - 15.1, hry = F.head[3] + f * 0.2
  p.cap('a', bx + 2.4, GY - 12, hx - 0.3, hy + 0.8, hry * 1.35)
  if (F.tail === 'curl') p.arc('t', bx - 3.6, GY - 9.6, 1.8, 0.15 * Math.PI, 1.95 * Math.PI, 1.6)
  if (F.tail === 'stub') p.cap('t', bx - 6.2, GY - 3.2, bx - 7.6, GY - 4.4, 1.5)
  return drawHead(p, F, hx, hy, blink ? 'closed' : 'open', 0, 1)
}
