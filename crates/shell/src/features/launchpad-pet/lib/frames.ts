/**
 * A coat's frames: each pose drawn as a small vector figure, then sampled
 * onto the dot grid. A frame is rows of role letters, `.` for empty cells.
 */

import { FRAME_COUNTS, type Pose } from '@/features/launchpad-pet/lib/behaviour'
import type { Animal, Coat, Role } from '@/features/launchpad-pet/lib/coats'
import { pen, ROLE_OF_ID, type Decal } from '@/features/launchpad-pet/lib/pen'
import { drawQuad, figureOf } from '@/features/launchpad-pet/lib/quadruped'
import { drawDuck, drawRabbit } from '@/features/launchpad-pet/lib/smallAnimals'

export type Frame = readonly string[]
type Cell = Role | '.'
export type Frames = Readonly<Record<Pose, readonly Frame[]>>

/** Subsamples per cell side. */
const SUB = 4
/** Share of a cell's subsamples one part must cover to claim it. */
const CLAIM = 0.36

const PHASES: Readonly<Record<Pose, number>> = {
  sit: 1, blink: 1, walk: FRAME_COUNTS.walk, run: FRAME_COUNTS.run, nap: FRAME_COUNTS.nap, startle: 1, leap: 1,
}
const LEAP_PHASE: Readonly<Record<Animal, number>> = { cat: 0, dog: 0, fox: 0, rabbit: 0.5, duck: 0.25 }

function boxOf(coat: Coat): readonly [number, number] {
  return coat.animal === 'rabbit' || coat.animal === 'duck' ? [28, 24] : [32, 24]
}

function draw(g: CanvasRenderingContext2D, coat: Coat, pose: Pose, phase: number): Decal[] {
  if (pose === 'leap') return draw(g, coat, 'run', LEAP_PHASE[coat.animal])
  const p = pen(g)
  if (coat.animal === 'rabbit') return drawRabbit(p, pose, phase)
  if (coat.animal === 'duck') return drawDuck(p, pose, phase)
  return drawQuad(p, figureOf(coat.animal, coat.shape), pose, phase)
}

/** The role covering most of each cell, if enough of it. */
function claim(data: Uint8ClampedArray, cols: number, rows: number): Cell[][] {
  const grid: Cell[][] = []
  const stride = cols * SUB
  for (let cy = 0; cy < rows; cy++) {
    const row: Cell[] = []
    for (let cx = 0; cx < cols; cx++) {
      const tally = new Map<Role, number>()
      let best: Role | null = null, bestN = 0
      for (let sy = 0; sy < SUB; sy++) for (let sx = 0; sx < SUB; sx++) {
        const i = ((cy * SUB + sy) * stride + cx * SUB + sx) * 4
        if (data[i + 3] < 250) continue
        const role = ROLE_OF_ID.get((data[i] << 16) | (data[i + 1] << 8) | data[i + 2])
        if (!role) continue
        const n = (tally.get(role) ?? 0) + 1
        tally.set(role, n)
        if (n > bestN) { bestN = n; best = role }
      }
      row.push(best && bestN >= SUB * SUB * CLAIM ? best : '.')
    }
    grid.push(row)
  }
  return grid
}

function placeDecals(grid: Cell[][], decals: readonly Decal[]): void {
  const put = (x: number, y: number, role: Role) => { if (grid[y]?.[x] !== undefined) grid[y][x] = role }
  for (const d of decals) {
    const x = Math.floor(d.x), y = Math.floor(d.y)
    if (d.state === 'closed') { put(x, y, 'c'); put(x - 1, y, 'c') }
    else if (d.state === 'wide') { put(x, y, d.role); put(x, y - 1, d.role); put(x - 1, y, d.role) }
    else if (d.state === 'open') { put(x, y, d.role); put(x, y - 1, d.role) }
    else put(x, y, d.role)
  }
}

let scratch: HTMLCanvasElement | null = null

export function sampleFrame(coat: Coat, pose: Pose, phase: number): Frame {
  const [cols, rows] = boxOf(coat)
  scratch ??= document.createElement('canvas')
  scratch.width = cols * SUB
  scratch.height = rows * SUB
  const g = scratch.getContext('2d', { willReadFrequently: true })
  if (!g) return Array.from({ length: rows }, () => '.'.repeat(cols))
  g.setTransform(SUB, 0, 0, SUB, 0, 0)
  g.clearRect(0, 0, cols, rows)
  const decals = draw(g, coat, pose, phase)
  const grid = claim(g.getImageData(0, 0, cols * SUB, rows * SUB).data, cols, rows)
  placeDecals(grid, decals)
  return grid.map((r) => r.join(''))
}

const previews = new Map<string, Frame>()

/** A coat sitting, for pickers. */
export function previewOf(coat: Coat): Frame {
  const hit = cache.get(coat.id)?.sit[0] ?? previews.get(coat.id)
  if (hit) return hit
  const frame = sampleFrame(coat, 'sit', 0)
  previews.set(coat.id, frame)
  return frame
}

const cache = new Map<string, Frames>()

/** Every frame of a coat, drawn once and kept. */
export function framesOf(coat: Coat): Frames {
  const hit = cache.get(coat.id)
  if (hit) return hit
  const poses = Object.keys(PHASES) as Pose[]
  const frames = Object.fromEntries(
    poses.map((pose) => {
      const n = PHASES[pose]
      return [pose, Array.from({ length: n }, (_, i) => sampleFrame(coat, pose, i / n))]
    }),
  ) as Record<Pose, Frame[]>
  cache.set(coat.id, frames)
  return frames
}
