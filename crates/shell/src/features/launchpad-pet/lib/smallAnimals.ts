/** Rabbits and ducks, side on and facing right, in a 28 by 24 cell box. */

import type { Pose } from '@/features/launchpad-pet/lib/behaviour'
import { TAU, type Decal, type Pen } from '@/features/launchpad-pet/lib/pen'

const GY = 23.6

export function drawRabbit(p: Pen, pose: Pose, phase: number): Decal[] {
  if (pose === 'nap') return rabbitNap(p, phase)
  if (pose === 'startle') return rabbitUp(p)
  const swing = (1 - Math.cos(phase * TAU)) / 2
  const t = pose === 'walk' ? swing * 0.75 : pose === 'run' ? swing : 0
  const run = pose === 'run'
  const bx = 12.6 + t * 1.4, by = GY - 5.6 - t * 2.4 - (run ? t * 0.8 : 0)
  const rx = 6.2 + t * 2.4, ry = 4.8 - t * 0.9, rot = -0.18 + t * 0.2
  const footX = 10.6 - t * 6.4
  p.cap('a', bx - rx * 0.4, by + ry * 0.35, footX + 1.4, GY - 1.2, 2.6 - t * 0.6)
  p.ell('f', footX, GY - 0.8, 3 - t * 0.6, 0.85)
  p.ell('b', bx - rx + 0.6, by - 0.6, 1.6, 1.6)
  p.ell('a', bx, by, rx, ry, rot)
  p.clipEll(bx, by, rx, ry, rot, () => p.ell('b', bx + rx * 0.45, by + ry * 0.7, rx * 0.45, ry * 0.55))
  const shX = bx + rx * 0.6, shY = by + ry * 0.4
  const pawX = shX + 0.6 + t * 4.2, pawY = GY - 0.6 - t * (run ? 2.6 : 1.4)
  p.cap('c', shX - 0.8, shY, pawX - 1.2, pawY, 1.3)
  p.cap('a', shX, shY, pawX, pawY, 1.4)
  const hx = bx + rx * 0.72 + 1.6, hy = by - ry * 0.85 - 1.4 + t * 1.2
  const back = t * 0.55 + (run ? 0.25 : 0)
  const ear = (x: number, y: number, role: 'a' | 'c') => {
    const ex = x - Math.sin(0.12 + back) * 7, ey = y - Math.cos(0.12 + back) * 7
    p.cap(role, x, y, ex, ey, 1.9)
    if (role === 'a') p.cap('p', x - 0.2, y - 0.9, x + (ex - x) * 0.82, y + (ey - y) * 0.82, 0.75)
  }
  ear(hx + 0.6, hy - 2, 'c')
  p.ell('a', hx, hy, 3.4, 3)
  ear(hx - 0.4, hy - 2, 'a')
  p.ell('m', hx + 2.5, hy + 1, 1.2, 1)
  return [
    { x: hx + 1.1, y: hy - 0.6, role: 'e', state: pose === 'blink' ? 'closed' : 'open' },
    { x: hx + 3.4, y: hy + 0.4, role: 'n', state: 'dot' },
  ]
}

function rabbitNap(p: Pen, phase: number): Decal[] {
  const b = Math.sin(phase * TAU) * 0.2
  p.ell('a', 13, GY - 3.6 - b / 2, 8.4, 3.6 + b)
  p.ell('b', 4.9, GY - 4.4, 1.6, 1.6)
  p.ell('a', 20.6, GY - 4.6, 3.4, 3)
  p.cap('c', 19.2, GY - 6.8, 12.4, GY - 7.6, 1.8)
  p.cap('a', 19.6, GY - 6.6, 13.4, GY - 8.6, 1.9)
  p.cap('p', 18.8, GY - 7, 14.6, GY - 8.3, 0.75)
  p.ell('m', 23, GY - 3.8, 1.2, 1)
  return [{ x: 21.4, y: GY - 5.2, role: 'e', state: 'closed' }, { x: 23.9, y: GY - 4.3, role: 'n', state: 'dot' }]
}

/** Startled animation. */
function rabbitUp(p: Pen): Decal[] {
  p.ell('f', 13.2, GY - 0.8, 3.2, 0.85)
  p.ell('a', 12.4, GY - 4.6, 4.4, 4.2)
  p.ell('b', 8.2, GY - 5.2, 1.5, 1.5)
  p.ell('a', 14, GY - 9.6, 3.6, 6.2, -0.12)
  p.ell('b', 15.4, GY - 9.4, 1.6, 4.2, -0.12)
  p.cap('a', 16.2, GY - 11.8, 17.4, GY - 9.8, 1.3)
  const hx = 15.8, hy = GY - 16.4
  p.cap('c', hx + 0.8, hy - 2, hx + 1.8, hy - 8.6, 1.8)
  p.ell('a', hx, hy, 3.4, 3.1)
  p.cap('a', hx - 0.4, hy - 2, hx - 0.8, hy - 9, 2)
  p.cap('p', hx - 0.5, hy - 2.8, hx - 0.8, hy - 8, 0.8)
  p.ell('m', hx + 2.6, hy + 1, 1.2, 1)
  return [{ x: hx + 1.2, y: hy - 0.6, role: 'e', state: 'wide' }, { x: hx + 3.5, y: hy + 0.4, role: 'n', state: 'dot' }]
}

export function drawDuck(p: Pen, pose: Pose, phase: number): Decal[] {
  const s = Math.sin(phase * TAU)
  const moving = pose === 'walk' || pose === 'run'
  let by = 16.6, rot = -0.06, hx = 20.4, hy = 7.8
  let wings: 'fold' | 'mid' | 'up' = 'fold'
  if (pose === 'walk') { rot += s * 0.07; hx += Math.max(0, s) * 0.5 }
  if (pose === 'run') { rot = -0.02; hx += 1.6; hy += 1.8; wings = s > 0 ? 'up' : 'mid' }
  if (pose === 'startle') { by -= 1.2; hy -= 1.6; wings = 'up' }
  if (pose === 'nap') by += 1.6
  const bx = 12.4, rx = 8, ry = 4.6
  if (pose !== 'nap') {
    const lift = moving ? s : 0
    const near = GY - 0.6 - Math.max(0, lift), far = GY - 0.6 - Math.max(0, -lift)
    p.cap('c', bx - 1.2, by + 3.4, bx - 1.4, far, 1)
    p.ell('f', bx - 0.6, far + 0.1, 1.3, 0.5)
    p.cap('f', bx + 1, by + 3.4, bx + 1.1, near, 1)
    p.ell('f', bx + 1.9, near + 0.1, 1.4, 0.5)
  }
  if (wings === 'up') p.poly('w', [[bx - 3, by - 2], [bx + 2.6, by - 2.4], [bx - 4.6, by - 10.4], [bx - 7.2, by - 8.8]])
  p.poly('t', [[bx - rx + 1.6, by - 1.6], [bx - rx - 2.4, by - 4.8], [bx - rx + 0.4, by + 0.8]])
  p.ell('a', bx, by, rx, ry, rot)
  const lift = wings === 'mid' ? -1 : 0
  p.clipEll(bx, by, rx, ry, rot, () => {
    p.ell('b', bx + rx * 0.62, by - 0.2, 3.6, 4.4)
    if (wings !== 'up') {
      p.ell('w', bx - 1.2, by - 0.6 + lift, 5.6, 2.6, rot - 0.1)
      p.ell('s', bx - 2.6, by + 0.1 + lift, 1.8, 0.8, rot - 0.1)
    }
  })
  if (wings === 'up') p.poly('w', [[bx - 1.4, by - 1.4], [bx + 3, by - 1.8], [bx - 1.6, by - 11.2], [bx - 4.6, by - 10]])
  if (pose === 'nap') {
    p.ell('h', bx + 2.6, by - ry + 0.6, 3.1, 2.6)
    p.ell('n', bx - 0.3, by - ry + 1.4, 1.6, 0.7, 0.3)
    return [{ x: bx + 3.6, y: by - ry + 0.2, role: 'e', state: 'closed' }]
  }
  p.cap('h', bx + rx * 0.64, by - ry * 0.45, hx - 0.6, hy + 1.4, 3)
  p.cap('r', bx + rx * 0.62 + 0.15, by - ry * 0.62 - 0.25, bx + rx * 0.66 + 0.35, by - ry * 0.62 - 0.7, 3.1)
  p.ell('h', hx, hy, 3.3, 2.9)
  p.ell('n', hx + 4, hy + 0.9, 2.1, 0.85)
  const eyes = pose === 'blink' ? 'closed' : pose === 'startle' ? 'wide' : 'open'
  return [{ x: hx + 1, y: hy - 0.7, role: 'e', state: eyes }]
}
