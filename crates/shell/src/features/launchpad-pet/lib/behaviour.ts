/** How the launchpad animal moves and reacts, as pure steps over a grid of cells. */

export type Mode = 'sit' | 'walk' | 'run' | 'look' | 'startle' | 'nap' | 'leap'
export type Pose = 'sit' | 'blink' | 'walk' | 'run' | 'nap' | 'startle' | 'leap'
export type Rand = () => number

export interface Point {
  x: number
  y: number
}

/** Cells `[x0, x1) x [y0, y1)` the animal must stay out of. */
export interface Rect {
  x0: number
  y0: number
  x1: number
  y1: number
}

export interface Leap {
  from: Point
  to: Point
  start: number
  ms: number
  /** What it goes back to on landing. */
  then: 'look' | 'run'
}

/** The ground in cells, the animal's frame size, and what it walks around. */
export interface Area {
  cols: number
  rows: number
  w: number
  h: number
  obstacles: readonly Rect[]
}

export interface Pet {
  x: number
  y: number
  facing: 1 | -1
  mode: Mode
  target: Point | null
  /** Cells a second. */
  speed: number
  /** Cells covered since it last started moving, which steps the frames. */
  walked: number
  /** Sitting: when it next wanders. Startled: when it starts to run. */
  until: number
  blinkUntil: number
  nextBlink: number
  lastClick: number
  mark: '!' | '?' | null
  markUntil: number
  lookAt: Point | null
  leap: Leap | null
  /** When it last ticked. */
  at: number
}

export const FRAME_COUNTS = { walk: 6, run: 4, nap: 1 } as const

export const TUNING = {
  napAfter: 120_000,
  walk: 6.4,
  run: 30,
  look: 22,
  wakeLook: 14,
  /** A click closer than this to its middle startles it. */
  near: 18,
  startleMs: 420,
  hopMs: 200,
  hop: 2,
  markMs: 1400,
  lookStayMs: 4000,
  blinkMs: 160,
  sitMinMs: 3000,
  sitSpreadMs: 5000,
  /** How far one wander goes, in cells. */
  wanderReach: 40,
  /** Cells per walking frame. */
  walkStride: 1,
  runStride: 1.8,
  leapMinMs: 420,
  leapMaxMs: 900,
  leapMsPerCell: 14,
} as const

const SAMPLES = 48

export function fits(area: Area, x: number, y: number): boolean {
  if (x < 0 || y < 0 || x + area.w > area.cols || y + area.h > area.rows) return false
  return !area.obstacles.some((o) => x < o.x1 && x + area.w > o.x0 && y < o.y1 && y + area.h > o.y0)
}

/** A random spot it fits, within `reach` cells of `near` if given, or with `score` the best scoring of a few. */
export function pickSpot(
  area: Area,
  rand: Rand,
  score?: (x: number, y: number) => number,
  near?: Point,
  reach = Infinity,
): Point | null {
  const spanX = area.cols - area.w, spanY = area.rows - area.h
  if (spanX < 0 || spanY < 0) return null
  const x0 = near ? Math.max(0, Math.floor(near.x - reach)) : 0
  const x1 = near ? Math.min(spanX, Math.ceil(near.x + reach)) : spanX
  const y0 = near ? Math.max(0, Math.floor(near.y - reach * 0.6)) : 0
  const y1 = near ? Math.min(spanY, Math.ceil(near.y + reach * 0.6)) : spanY
  let best: Point | null = null
  let bestScore = -Infinity
  for (let i = 0; i < SAMPLES; i++) {
    const x = x0 + Math.floor(rand() * (x1 - x0 + 1)), y = y0 + Math.floor(rand() * (y1 - y0 + 1))
    if (!fits(area, x, y)) continue
    if (!score) return { x, y }
    const s = score(x, y)
    if (s > bestScore) { best = { x, y }; bestScore = s }
  }
  return best
}

/** The fitting spot nearest to `want`. */
function nearestSpot(area: Area, want: Point): Point | null {
  const cx = Math.round(want.x), cy = Math.round(want.y)
  const reach = Math.max(area.cols, area.rows)
  for (let r = 0; r <= reach; r++) {
    let best: Point | null = null, bestD = Infinity
    for (let dy = -r; dy <= r; dy++) {
      const edge = Math.abs(dy) === r
      for (let dx = -r; dx <= r; dx += edge ? 1 : 2 * r || 1) {
        const d = dx * dx + dy * dy
        if (d < bestD && fits(area, cx + dx, cy + dy)) { best = { x: cx + dx, y: cy + dy }; bestD = d }
      }
    }
    if (best) return best
  }
  return null
}

export function pathClear(area: Area, from: Point, to: Point): boolean {
  const steps = Math.ceil(Math.hypot(to.x - from.x, to.y - from.y) * 2)
  for (let i = 1; i <= steps; i++) {
    const t = i / steps
    if (!fits(area, Math.round(from.x + (to.x - from.x) * t), Math.round(from.y + (to.y - from.y) * t))) return false
  }
  return true
}

/** The first free spot on the way to `to` once something has blocked it. */
function landingPast(area: Area, from: Point, to: Point): Point {
  const steps = Math.ceil(Math.hypot(to.x - from.x, to.y - from.y) * 2)
  let blocked = false
  for (let i = 1; i <= steps; i++) {
    const t = i / steps
    const x = Math.round(from.x + (to.x - from.x) * t), y = Math.round(from.y + (to.y - from.y) * t)
    if (!fits(area, x, y)) blocked = true
    else if (blocked) return { x, y }
  }
  return to
}

const middle = (pet: Pet, area: Area): Point => ({ x: pet.x + area.w / 2, y: pet.y + area.h / 2 })

/** An animal the layout moved onto an obstacle or off the ground steps to the nearest free spot. */
export function reseat(pet: Pet, area: Area, now: number): Pet {
  if (fits(area, Math.round(pet.x), Math.round(pet.y))) return pet
  const spot = nearestSpot(area, { x: pet.x, y: pet.y })
  if (!spot) return pet
  return { ...pet, ...spot, target: null, mode: pet.mode === 'nap' ? 'nap' : 'sit', at: now }
}

function sat(pet: Pet, now: number, rand: Rand): Pet {
  const until = now + TUNING.sitMinMs + rand() * TUNING.sitSpreadMs
  return { ...pet, mode: 'sit', target: null, leap: null, walked: 0, until, nextBlink: now + 1200 + rand() * 2500 }
}

export function spawn(area: Area, now: number, rand: Rand): Pet {
  const spot = pickSpot(area, rand) ?? { x: 0, y: 0 }
  const pet: Pet = {
    ...spot, facing: 1, mode: 'sit', target: null, speed: 0, walked: 0, until: 0, blinkUntil: 0, nextBlink: 0,
    lastClick: now, mark: null, markUntil: 0, lookAt: null, leap: null, at: now,
  }
  return sat(pet, now, rand)
}

/**
 * Moves toward the target. Blocked, a wanderer slides along the obstacle or
 * stops; anything else reports `blocked` so it can leap.
 */
function step(pet: Pet, area: Area, dt: number, slide: boolean): { pet: Pet; done: boolean; blocked?: boolean } {
  const t = pet.target
  if (!t) return { pet, done: true }
  const dx = t.x - pet.x, dy = t.y - pet.y, dist = Math.hypot(dx, dy)
  if (dist < 0.3) return { pet: { ...pet, x: t.x, y: t.y, target: null }, done: true }
  const move = Math.min(dist, pet.speed * dt)
  const nx = pet.x + (dx / dist) * move, ny = pet.y + (dy / dist) * move
  const ok = (x: number, y: number) => fits(area, Math.round(x), Math.round(y))
  const facing = Math.abs(dx) > 0.5 ? (dx > 0 ? 1 : -1) : pet.facing
  const moved = (x: number, y: number) => ({ pet: { ...pet, x, y, facing, walked: pet.walked + move }, done: false })
  if (ok(nx, ny)) return moved(nx, ny)
  if (!slide) return { pet, done: false, blocked: true }
  if (ok(nx, pet.y)) return moved(nx, pet.y)
  if (ok(pet.x, ny)) return moved(pet.x, ny)
  return { pet: { ...pet, target: null }, done: true }
}

export function tick(pet: Pet, area: Area, now: number, rand: Rand, still: boolean): Pet {
  const dt = Math.min(0.1, Math.max(0, (now - pet.at) / 1000))
  let p: Pet = { ...pet, at: now }
  if (p.markUntil && now > p.markUntil) p = { ...p, mark: null, markUntil: 0 }
  if (still) return p.mode === 'sit' && !p.target ? p : sat(p, now, rand)
  switch (p.mode) {
    case 'sit': {
      if (now > p.nextBlink) p = { ...p, blinkUntil: now + TUNING.blinkMs, nextBlink: now + 2500 + rand() * 4000 }
      if (now - p.lastClick > TUNING.napAfter) return { ...p, mode: 'nap', until: Infinity }
      if (now <= p.until) return p
      const open = (x: number, y: number) => (pathClear(area, p, { x, y }) ? rand() : -Infinity)
      const spot = pickSpot(area, rand, open, p, TUNING.wanderReach) ?? pickSpot(area, rand, open)
      return spot ? { ...p, mode: 'walk', target: spot, speed: TUNING.walk, walked: 0 } : { ...p, until: now + 3000 }
    }
    case 'walk': case 'run': case 'look': {
      const { pet: moved, done, blocked } = step(p, area, dt, p.mode === 'walk')
      if (blocked && p.target && (p.mode === 'look' || p.mode === 'run')) return leap(p, area, p.target, p.mode, now)
      if (!done) return moved
      const rested = sat(moved, now, rand)
      if (p.mode !== 'look' || !p.lookAt) return rested
      const facing = p.lookAt.x >= middle(rested, area).x ? 1 : -1
      return { ...rested, facing, mark: '?', markUntil: now + TUNING.markMs, until: now + TUNING.lookStayMs }
    }
    case 'startle':
      return now > p.until ? { ...p, mode: 'run', speed: TUNING.run, walked: 0 } : p
    case 'leap': {
      const l = p.leap
      if (!l) return sat(p, now, rand)
      const t = (now - l.start) / l.ms
      if (t >= 1) return { ...p, ...l.to, mode: l.then, leap: null, walked: 0 }
      return { ...p, x: l.from.x + (l.to.x - l.from.x) * t, y: l.from.y + (l.to.y - l.from.y) * t }
    }
    case 'nap':
      return p
  }
}

function leap(p: Pet, area: Area, target: Point, then: Leap['then'], now: number): Pet {
  const to = landingPast(area, p, target)
  const dist = Math.hypot(to.x - p.x, to.y - p.y)
  const ms = Math.min(TUNING.leapMaxMs, Math.max(TUNING.leapMinMs, 300 + dist * TUNING.leapMsPerCell))
  const facing = to.x > p.x + 0.5 ? 1 : to.x < p.x - 0.5 ? -1 : p.facing
  return { ...p, mode: 'leap', facing, leap: { from: { x: p.x, y: p.y }, to, start: now, ms, then } }
}

/** A click at `at` (in cells): close by it startles and flees, further away it comes to look. */
export function poke(pet: Pet, area: Area, at: Point, now: number, rand: Rand, still: boolean): Pet {
  if (pet.mode === 'leap') return { ...pet, lastClick: now }
  const c = middle(pet, area)
  const near = Math.hypot(at.x - c.x, at.y - c.y) < TUNING.near
  const base: Pet = { ...pet, lastClick: now, facing: at.x >= c.x ? 1 : -1, at: now }
  if (still) return { ...base, mode: 'sit', target: null, mark: near ? '!' : '?', markUntil: now + TUNING.markMs }
  if (near) {
    const away = pickSpot(area, rand, (x, y) => Math.hypot(x + area.w / 2 - at.x, y + area.h / 2 - at.y))
    const until = now + TUNING.startleMs
    const target = away ?? { x: pet.x, y: pet.y }
    return { ...base, mode: 'startle', mark: '!', markUntil: now + 900, until, target, walked: 0 }
  }
  const target = nearestSpot(area, { x: at.x - area.w / 2, y: at.y - area.h + 2 })
  const speed = pet.mode === 'nap' ? TUNING.wakeLook : TUNING.look
  return { ...base, mode: 'look', target, speed, walked: 0, lookAt: at, mark: null, markUntil: 0 }
}

export function pose(pet: Pet, now: number): { pose: Pose; index: number; hop: number } {
  switch (pet.mode) {
    case 'walk': case 'look':
      return { pose: 'walk', index: Math.floor(pet.walked / TUNING.walkStride) % FRAME_COUNTS.walk, hop: 0 }
    case 'run':
      return { pose: 'run', index: Math.floor(pet.walked / TUNING.runStride) % FRAME_COUNTS.run, hop: 0 }
    case 'nap':
      return { pose: 'nap', index: 0, hop: 0 }
    case 'startle':
      return { pose: 'startle', index: 0, hop: now < pet.until - (TUNING.startleMs - TUNING.hopMs) ? TUNING.hop : 0 }
    case 'leap': {
      const l = pet.leap
      if (!l) return { pose: 'leap', index: 0, hop: 0 }
      const t = Math.min(1, Math.max(0, (now - l.start) / l.ms))
      const height = Math.min(14, Math.max(5, 4 + Math.hypot(l.to.x - l.from.x, l.to.y - l.from.y) * 0.3))
      return { pose: 'leap', index: 0, hop: Math.round(height * 4 * t * (1 - t)) }
    }
    default:
      return { pose: now < pet.blinkUntil ? 'blink' : 'sit', index: 0, hop: 0 }
  }
}

/** `'frame'` while it moves, else the milliseconds until it next changes, or null when nothing is due, as in a nap. */
export function nextWake(pet: Pet, now: number, still: boolean): 'frame' | number | null {
  const moving = pet.mode !== 'sit' && pet.mode !== 'nap'
  if (moving && !still) return 'frame'
  if (pet.mode === 'nap') return null
  const due = (still
    ? [pet.markUntil]
    : [pet.nextBlink, pet.blinkUntil, pet.until, pet.lastClick + TUNING.napAfter, pet.markUntil]
  )
    .filter((t) => t > now)
  return due.length ? Math.min(...due) - now : null
}
