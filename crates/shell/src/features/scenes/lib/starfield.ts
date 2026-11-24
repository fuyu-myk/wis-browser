/**
 * The real sky for the night sky scene. Before each frame every bright star is placed for the place and moment and
 * drawn into the pane's cells: R the star's brightness, G its colour (or a letter of a name), B 150 on a figure's
 * line and 255 on a letter, and A the glow it spreads over its four nearest cells, so it glides as the sky turns.
 * The shader draws the Milky Way itself, from the turn given with the cells, from the view's directions to
 * galactic coordinates. The place is the time zone's.
 */

import { FIGURES, STARS } from '@/features/scenes/data/stars'
import { ZONES } from '@/features/scenes/data/zones'
import type { Field, SceneExtras, ScenePrepare } from '@/features/scenes/lib/renderer'
import { siderealTime, wallClock } from '@/features/scenes/lib/sky'

type Vec3 = readonly [number, number, number]

const RAD = Math.PI / 180
const TIMELAPSE = 60
const STEP_MS = 250
const RESTART_MS = 5000
const HORIZON = 0.8
const TOP_ALT = 62 * RAD
/** Columns per row of the same length: cells are 12 pixels tall and 7 wide. */
const ASPECT = 12 / 7
/** The glyphs of names. */
export const LETTERS = ' ABCDEFGHIJKLMNOPQRSTUVWXYZ'
const LINE = 150
const LETTER = 255
/** Blank cells kept between two names, more than the three between the words of one. */
const NAME_GAP = 5
/** Rows over the horizon that hills and pines may cover, kept clear of names. */
const GROUND_ROWS = 6
/** Equatorial (J2000) to galactic coordinates, by rows. */
const GALACTIC: readonly Vec3[] = [
  [-0.0548755604, -0.8734370902, -0.4838350155],
  [0.4941094279, -0.44482963, 0.7469822445],
  [-0.867666149, -0.1980763734, 0.4559837762],
]

/** The local east, north and up, in equatorial coordinates. */
export interface SkyBasis {
  east: Vec3
  north: Vec3
  up: Vec3
}

const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]

/** At latitude `lat` and local sidereal time `lst`, both in radians. */
export function skyBasis(lat: number, lst: number): SkyBasis {
  const sl = Math.sin(lat), cl = Math.cos(lat), st = Math.sin(lst), ct = Math.cos(lst)
  return { east: [-st, ct, 0], north: [-sl * ct, -sl * st, cl], up: [cl * ct, cl * st, sl] }
}

/** The unit vector towards right ascension `ra` and declination `dec`, in radians. */
export function towards(ra: number, dec: number): Vec3 {
  return [Math.cos(dec) * Math.cos(ra), Math.cos(dec) * Math.sin(ra), Math.sin(dec)]
}

/** Altitude and azimuth (from north, clockwise) of direction `v`, in radians. */
export function altAz(v: Vec3, basis: SkyBasis): [number, number] {
  const az = Math.atan2(dot(v, basis.east), dot(v, basis.north))
  return [Math.asin(Math.max(-1, Math.min(1, dot(v, basis.up)))), (az + 2 * Math.PI) % (2 * Math.PI)]
}

/** Column-major turn from the view's east, north and up to galactic coordinates. */
export function galacticTurn(basis: SkyBasis, out = new Float32Array(9)): Float32Array {
  const columns = [basis.east, basis.north, basis.up]
  for (let c = 0; c < 3; c++) for (let r = 0; r < 3; r++) out[c * 3 + r] = dot(GALACTIC[r], columns[c])
  return out
}

/** The azimuth the view faces, in radians, for option value `value`: Auto faces the equator. */
export function facingOf(value: number, lat: number): number {
  if (value < 0.125) return lat < 0 ? 0 : Math.PI
  return ((Math.round(value * 4) - 1) * Math.PI) / 2
}

/** The time zone's principal place, in degrees; elsewhere, such as UTC, the equator at the zone's offset. */
export function placeOf(tz: string, ms: number): { lat: number; lon: number } {
  if (Object.prototype.hasOwnProperty.call(ZONES, tz)) return { lat: ZONES[tz][0], lon: ZONES[tz][1] }
  let offset = 0
  try {
    const w = wallClock(ms, tz)
    offset = (Date.UTC(w.y, w.mo - 1, w.d) + w.h * 3_600_000 - ms) / 3_600_000
  } catch {
    // Not a zone at all: Greenwich.
  }
  return { lat: 0, lon: ((offset * 15 + 540) % 360) - 180 }
}

/** The sidereal time that puts the most of the Milky Way in view at latitude `lat` facing `facing` (radians). */
export function bestSidereal(lat: number, facing: number): number {
  let best = 0, bestScore = -1
  for (let k = 0; k < 96; k++) {
    const lst = (k / 96) * 2 * Math.PI
    const { east, north, up } = skyBasis(lat, lst)
    let score = 0
    for (let i = -6; i <= 6; i++) {
      for (let j = 1; j <= 6; j++) {
        const az = facing + i * 0.15, alt = j * 0.16
        const de = Math.cos(alt) * Math.sin(az), dn = Math.cos(alt) * Math.cos(az), du = Math.sin(alt)
        const at = (r: number) => east[r] * de + north[r] * dn + up[r] * du
        const g = GALACTIC.map((row) => dot(row, [at(0), at(1), at(2)]))
        const l = Math.atan2(g[1], g[0]), b = Math.asin(Math.max(-1, Math.min(1, g[2])))
        score += Math.exp((-b * b) / 0.03) * (0.3 + Math.exp((-l * l) / 0.9))
      }
    }
    if (score > bestScore) {
      bestScore = score
      best = lst
    }
  }
  return best
}

interface Figure {
  /** Pairs of star indices. */
  lines: readonly number[]
  stars: readonly number[]
  /** Each glyph of the spaced capitals as its index in LETTERS. */
  label: readonly number[]
}

interface Catalogue {
  /** Unit vectors, three numbers a star. */
  dirs: Float32Array
  /** Brightness, 0 to 1. */
  weight: Float32Array
  /** Colour, from blue-white at 0 to orange at 255. */
  tint: Uint8Array
  figures: readonly Figure[]
}

let catalogue: Catalogue | null = null
/** The timelapse's start, shared by every pane so that panes started apart show one sky. */
const timelapse = { anchor: 0, last: Number.NEGATIVE_INFINITY }

function decode(): Catalogue {
  const n = STARS.length / 4
  const dirs = new Float32Array(n * 3), weight = new Float32Array(n), tint = new Uint8Array(n)
  for (let i = 0, ra = 0; i < n; i++) {
    ra += STARS[i * 4]
    dirs.set(towards((ra / 10) * RAD, (STARS[i * 4 + 1] / 10) * RAD), i * 3)
    weight[i] = Math.pow(Math.min(1, Math.max(0, (5.8 - STARS[i * 4 + 2] / 10) / 6)), 1.2)
    tint[i] = Math.round(Math.min(1, Math.max(0, (STARS[i * 4 + 3] / 10 + 0.3) / 2.3)) * 255)
  }
  const figures = FIGURES.map(([name, lines]) => ({
    lines,
    stars: [...new Set(lines)],
    label: [...name.toUpperCase().split('').join(' ')].map((c) => Math.max(0, LETTERS.indexOf(c))),
  }))
  return { dirs, weight, tint, figures }
}

/** Grid positions of every star, three numbers each: column, row and altitude. */
function project(sky: Catalogue, basis: SkyBasis, facing: number, grid: Field['grid'], pos: Float32Array): void {
  const { east: e, north: n, up: u } = basis, d = sky.dirs
  const hy = grid[1] * HORIZON, perRad = hy / TOP_ALT
  for (let i = 0; i < sky.weight.length; i++) {
    const x = d[i * 3], y = d[i * 3 + 1], z = d[i * 3 + 2]
    const alt = Math.asin(Math.max(-1, Math.min(1, x * u[0] + y * u[1] + z * u[2])))
    let daz = Math.atan2(x * e[0] + y * e[1] + z * e[2], x * n[0] + y * n[1] + z * n[2]) - facing
    daz = Math.atan2(Math.sin(daz), Math.cos(daz))
    pos[i * 3] = grid[0] / 2 + daz * perRad * ASPECT
    pos[i * 3 + 1] = hy - alt * perRad
    pos[i * 3 + 2] = alt
  }
}

function drawStars(sky: Catalogue, pos: Float32Array, cols: number, rows: number, buf: Uint8Array): void {
  for (let i = 0; i < sky.weight.length; i++) {
    const x = pos[i * 3], y = pos[i * 3 + 1], alt = pos[i * 3 + 2]
    if (alt < -0.02 || x < 0 || x >= cols || y < 0 || y >= rows) continue
    const w = sky.weight[i] * Math.min(1, Math.max(0.15, alt / 0.2))
    const o = (Math.floor(y) * cols + Math.floor(x)) * 4
    if (w * 255 > buf[o]) {
      buf[o] = Math.round(w * 255)
      buf[o + 1] = sky.tint[i]
    }
    const fx = x - 0.5, fy = y - 0.5, x0 = Math.floor(fx), y0 = Math.floor(fy), ax = fx - x0, ay = fy - y0
    for (let k = 0; k < 4; k++) {
      const gx = x0 + (k & 1), gy = y0 + (k >> 1)
      if (gx < 0 || gy < 0 || gx >= cols || gy >= rows) continue
      const share = ((k & 1) ? ax : 1 - ax) * ((k >> 1) ? ay : 1 - ay)
      const q = (gy * cols + gx) * 4 + 3
      buf[q] = Math.min(255, buf[q] + Math.round(w * w * share * 255))
    }
  }
}

function drawLines(figure: Figure, pos: Float32Array, cols: number, rows: number, buf: Uint8Array): void {
  for (let s = 0; s < figure.lines.length; s += 2) {
    const a = figure.lines[s] * 3, b = figure.lines[s + 1] * 3
    if (pos[a + 2] < 0.03 || pos[b + 2] < 0.03 || Math.abs(pos[a] - pos[b]) > cols / 2) continue
    const dx = pos[b] - pos[a], dy = pos[b + 1] - pos[a + 1], steps = Math.ceil(Math.hypot(dx, dy * 1.7))
    for (let k = 1; k < steps; k++) {
      const x = Math.floor(pos[a] + (dx * k) / steps), y = Math.floor(pos[a + 1] + (dy * k) / steps)
      if (x < 0 || y < 0 || x >= cols || y >= rows) continue
      const o = (y * cols + x) * 4
      if (buf[o] === 0 && buf[o + 2] !== LETTER) buf[o + 2] = LINE
    }
  }
}

/**
 * The name of a figure with at least half its stars in view, under them and within the grid, in the first row where
 * no bright star is in the way and no other name is on or beside it; fainter stars give way.
 */
function drawLabel(figure: Figure, pos: Float32Array, cols: number, rows: number, buf: Uint8Array): void {
  let sx = 0, low = -1, seen = 0
  for (const i of figure.stars) {
    const x = pos[i * 3], y = pos[i * 3 + 1]
    if (pos[i * 3 + 2] < 0.03 || x < 0 || x >= cols || y < 0) continue
    sx += x
    low = Math.max(low, y)
    seen++
  }
  if (seen * 2 < figure.stars.length) return
  const length = figure.label.length
  const left = Math.max(0, Math.min(cols - length, Math.round(sx / seen - length / 2)))
  const inside = (x: number) => x >= 0 && x < cols
  const clear = (y: number) => {
    for (let x = left - NAME_GAP; x < left + length + NAME_GAP; x++) {
      const o = (y * cols + x) * 4
      if (inside(x) && (buf[o + 2] === LETTER || (x >= left && x < left + length && buf[o] >= 80))) return false
    }
    return true
  }
  const lowest = rows * HORIZON - GROUND_ROWS
  const y = [2, 3, 4, 5, 1].map((d) => Math.round(low + d)).find((r) => r >= 1 && r < lowest && clear(r))
  if (y === undefined) return
  figure.label.forEach((letter, c) => {
    if (letter === 0 || !inside(left + c)) return
    const o = (y * cols + left + c) * 4
    buf[o] = 0
    buf[o + 1] = letter
    buf[o + 2] = LETTER
  })
}

/** The pane's part of the grid's cells. */
function sliceOf(buf: Uint8Array, field: Field, out: Uint8Array): Uint8Array {
  const [gw] = field.grid, [x, y] = field.origin, [w, h] = field.size
  for (let r = 0; r < h; r++) out.set(buf.subarray(((y + r) * gw + x) * 4, ((y + r) * gw + x + w) * 4), r * w * 4)
  return out
}

/**
 * The night sky's prepare. Option slot 0 is the facing, slot 1 shows the constellations' figures and names. Live,
 * the sky starts at the real moment and turns at TIMELAPSE; still, it shows the Milky Way at its best. Every pane
 * draws the whole grid on the shared timelapse. Between steps it gives back the same cells.
 */
export function createStarfield(tz = new Intl.DateTimeFormat().resolvedOptions().timeZone): ScenePrepare {
  const sky = (catalogue ??= decode())
  const pos = new Float32Array(sky.weight.length * 3), mat = new Float32Array(9)
  let place: { lat: number; lon: number } | null = null
  let best: { facing: number; lst: number } | null = null
  let buf = new Uint8Array(0), slice = new Uint8Array(0)
  let last: { key: string; out: SceneExtras } | null = null

  return (frame, field) => {
    place ??= placeOf(tz, frame.now)
    const lat = place.lat * RAD, facing = facingOf(frame.opts[0] ?? 0, place.lat), figures = (frame.opts[1] ?? 0) > 0.5
    if (!frame.still) {
      if (frame.now < timelapse.last || frame.now - timelapse.last > RESTART_MS) timelapse.anchor = frame.now
      timelapse.last = frame.now
    }
    const step = frame.still ? -1 : Math.floor((frame.now - timelapse.anchor) / STEP_MS)
    const key = `${timelapse.anchor} ${step} ${facing} ${figures} ${field.grid} ${field.origin} ${field.size}`
    if (last?.key === key) return last.out
    let lst: number
    if (frame.still) {
      if (best?.facing !== facing) best = { facing, lst: bestSidereal(lat, facing) }
      lst = best.lst
    } else {
      lst = siderealTime(timelapse.anchor + step * STEP_MS * TIMELAPSE, place.lon)
    }
    const basis = skyBasis(lat, lst)
    const [cols, rows] = field.grid
    if (buf.length === cols * rows * 4) buf.fill(0)
    else buf = new Uint8Array(cols * rows * 4)
    project(sky, basis, facing, field.grid, pos)
    drawStars(sky, pos, cols, rows, buf)
    if (figures) {
      for (const figure of sky.figures) {
        drawLines(figure, pos, cols, rows, buf)
        drawLabel(figure, pos, cols, rows, buf)
      }
    }
    const [w, h] = field.size, whole = w === cols && h === rows
    if (!whole && slice.length !== w * h * 4) slice = new Uint8Array(w * h * 4)
    const hy = rows * HORIZON
    const cells = whole ? buf : sliceOf(buf, field, slice)
    last = { key, out: { cells, mat: galacticTurn(basis, mat), vec: [facing, hy / TOP_ALT, hy, 0] } }
    return last.out
  }
}
