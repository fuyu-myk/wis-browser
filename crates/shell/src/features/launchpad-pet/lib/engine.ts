/**
 * Runs the launchpad animal. Every change to what it shows costs WebKit's GPU
 * process, so it shows a change only when its cell, pose or mark changes, at
 * most 15 times a second while it moves, and otherwise sleeps until its next
 * blink or wander. A nap is shown once and then costs nothing. Frames are
 * images painted once (`sprites.ts`); a ring of four image elements holds the
 * animal and its trail, so a step swaps one image and fades the rest.
 */

import { motionStill } from '@/lib/motion'
import {
  nextWake, poke, pose, reseat, spawn, tick, type Area, type Pet, type Rect,
} from '@/features/launchpad-pet/lib/behaviour'
import type { Coat } from '@/features/launchpad-pet/lib/coats'
import { framesOf, type Frames } from '@/features/launchpad-pet/lib/frames'
import { headCell } from '@/features/launchpad-pet/lib/paint'
import { spritesOf, type Sprites } from '@/features/launchpad-pet/lib/sprites'

export interface PetSetup {
  /** An empty element the animal's images go in, at the launchpad's top left. */
  layer: HTMLElement
  /** The launchpad: the ground it walks on and where clicks land. */
  host: HTMLElement
  /** Elements it walks around. */
  obstacleSelector: string
  coat: Coat
  cell: number
}

export interface PetHandle {
  setCoat(coat: Coat): void
  setCell(cell: number): void
  stop(): void
}

const FRAME_MS = 66
/** Trail opacity by age, newest first. */
const TRAIL_ALPHAS = [0.18, 0.12, 0.06]
const RING = TRAIL_ALPHAS.length + 1
const KEEP_CLEAR = 2
const INTERACTIVE = 'a, button, input, textarea, select, label, form, [role="button"], [contenteditable="true"]'

function decode(url: string): Promise<void> {
  const img = new Image()
  img.src = url
  return img.decode().catch(() => undefined)
}

export function startPet(setup: PetSetup): PetHandle {
  const { layer, host } = setup
  const motion = window.matchMedia('(prefers-reduced-motion: reduce)')
  /** Reduce Motion, from macOS or from the app's own Motion setting. */
  const still = () => motion.matches || motionStill()
  const watched = new Set<Element>()
  const resize = new ResizeObserver(() => { settle(performance.now()); drawn = ''; wake() })
  const imgs = Array.from({ length: RING }, () => {
    const img = Object.assign(document.createElement('img'), { alt: '', draggable: false })
    return layer.appendChild(img)
  })
  const glyphs = Array.from({ length: 3 }, () => layer.appendChild(document.createElement('span')))
  let coat = setup.coat, cell = setup.cell
  let frames: Frames = framesOf(coat)
  let sprites: Sprites | null = null, spritesKey = '', loading = 0
  let area = measure()
  let pet: Pet = spawn(area, performance.now(), Math.random)
  let drawn = '', front = 0, placed: { x: number; y: number } | null = null
  let raf = 0, timer = 0, stopped = false

  function measure(): Area {
    const box = host.getBoundingClientRect()
    const sit = frames.sit[0]
    const toCells = (r: DOMRect): Rect => ({
      x0: Math.floor((r.left - box.left + host.scrollLeft) / cell) - KEEP_CLEAR,
      y0: Math.floor((r.top - box.top + host.scrollTop) / cell) - KEEP_CLEAR,
      x1: Math.ceil((r.right - box.left + host.scrollLeft) / cell) + KEEP_CLEAR,
      y1: Math.ceil((r.bottom - box.top + host.scrollTop) / cell) + KEEP_CLEAR,
    })
    const found = [...host.querySelectorAll(setup.obstacleSelector)]
    for (const el of found) if (!watched.has(el)) { watched.add(el); resize.observe(el) }
    const obstacles = found
      .map((el) => el.getBoundingClientRect())
      .filter((r) => r.width > 0)
      .map(toCells)
    const cols = Math.floor(host.clientWidth / cell), rows = Math.floor(host.clientHeight / cell)
    return { cols, rows, w: sit[0].length, h: sit.length, obstacles }
  }

  /** Paints the coat's frames for this size and theme, once, then shows them. */
  function loadSprites(): void {
    const outline = document.body.dataset.mode === 'light'
    const dpr = Math.min(2, window.devicePixelRatio || 1)
    const key = `${coat.id}|${cell}|${outline}|${dpr}`
    if (key === spritesKey) return
    spritesKey = key
    const token = ++loading
    spritesOf(coat, cell, outline, dpr)
      .then(async (next) => {
        await Promise.all(Object.values(next.urls).flat().map((url) => decode(url)))
        if (token !== loading || stopped) { next.release(); return }
        sprites?.release()
        sprites = next
        for (const img of imgs) { img.style.width = `${next.width}px`; img.style.height = `${next.height}px` }
        drawn = ''
        wake()
      })
      .catch(() => { if (token === loading) spritesKey = '' })
  }

  function settle(now: number): void {
    area = measure()
    pet = reseat(pet, area, now)
  }

  function show(el: HTMLImageElement, url: string, x: number, y: number, flip: boolean): void {
    if (el.getAttribute('src') !== url) el.src = url
    el.style.transform = `translate(${x * cell}px, ${y * cell}px)${flip ? ' scaleX(-1)' : ''}`
    el.style.opacity = '1'
  }

  function render(now: number): void {
    loadSprites()
    if (!sprites) return
    const { pose: p, index, hop } = pose(pet, now)
    const frame = frames[p][index] ?? frames.sit[0]
    const url = sprites.urls[p][index] ?? sprites.urls.sit[0]
    const x = Math.round(pet.x), y = Math.round(pet.y) - hop, flip = pet.facing < 0
    const moving = (p === 'walk' || p === 'run' || p === 'leap') && !still()
    const asleep = pet.mode === 'nap'
    const key = `${x},${y},${flip},${url},${pet.mark},${asleep}`
    if (key === drawn) return
    if (moving && placed && (placed.x !== x || placed.y !== y)) front = (front + 1) % RING
    drawn = key
    placed = { x, y }
    show(imgs[front], url, x, y, flip)
    TRAIL_ALPHAS.forEach((alpha, age) => {
      imgs[(front - age - 1 + RING) % RING].style.opacity = moving ? String(alpha) : '0'
    })
    const head = headCell(frame, flip), size = cell * 2
    const hx = (x + head.x) * cell, hy = (y + head.y) * cell
    type Mark = readonly [text: string, x: number, y: number, opacity: number]
    const zzz = (i: number): Mark => [i === 1 ? 'Z' : 'z', hx + (1 + i) * size, hy - (1 + i) * size, 0.85 - i * 0.25]
    const mark: Mark | null = pet.mark ? [pet.mark, hx - size / 4, hy - 2 * size, 1] : null
    const marks: readonly Mark[] = mark ? [mark] : asleep ? [0, 1, 2].map(zzz) : []
    glyphs.forEach((span, i) => {
      const m = marks[i]
      span.style.opacity = m ? String(m[3]) : '0'
      if (!m) return
      span.textContent = m[0]
      span.style.fontSize = `${size}px`
      span.style.transform = `translate(${m[1]}px, ${m[2]}px)`
    })
  }

  function schedule(now: number): void {
    clearTimeout(timer)
    if (stopped || document.hidden || host.clientWidth === 0) return
    const wake = nextWake(pet, now, still())
    const delay = wake === 'frame' ? FRAME_MS : wake
    if (delay === null) return
    timer = window.setTimeout(() => { raf = requestAnimationFrame(loop) }, Math.max(FRAME_MS, Math.min(delay, 60_000)))
  }

  function loop(now: number): void {
    raf = 0
    if (pet.mode === 'sit' || pet.mode === 'nap') settle(now)
    pet = tick(pet, area, now, Math.random, still())
    render(now)
    schedule(now)
  }

  function wake(): void {
    clearTimeout(timer)
    if (!raf && !stopped && !document.hidden) raf = requestAnimationFrame(loop)
  }

  function restyle(): void {
    settle(performance.now())
    sprites?.release()
    sprites = null
    spritesKey = ''
    for (const img of imgs) img.style.opacity = '0'
    for (const span of glyphs) span.style.opacity = '0'
    placed = null
    drawn = ''
    wake()
  }

  const onPointerDown = (e: PointerEvent) => {
    if (e.button !== 0 || (e.target instanceof Element && e.target.closest(INTERACTIVE))) return
    const box = host.getBoundingClientRect(), now = performance.now()
    settle(now)
    const at = { x: (e.clientX - box.left + host.scrollLeft) / cell, y: (e.clientY - box.top + host.scrollTop) / cell }
    pet = poke(tick(pet, area, now, Math.random, still()), area, at, now, Math.random, still())
    wake()
  }
  const onVisibility = () => {
    if (document.hidden) { clearTimeout(timer); cancelAnimationFrame(raf); raf = 0 }
    else { pet = { ...pet, at: performance.now() }; wake() }
  }
  const theme = new MutationObserver(() => { drawn = ''; wake() })

  host.addEventListener('pointerdown', onPointerDown)
  document.addEventListener('visibilitychange', onVisibility)
  motion.addEventListener('change', wake)
  resize.observe(host)
  theme.observe(document.body, { attributes: true, attributeFilter: ['data-mode', 'class'] })
  wake()

  return {
    setCoat(next) {
      if (next.id === coat.id) return
      coat = next
      frames = framesOf(coat)
      restyle()
    },
    setCell(next) {
      if (next === cell) return
      const scale = cell / next
      cell = next
      const mode = pet.mode === 'nap' ? 'nap' : 'sit'
      pet = { ...pet, x: Math.round(pet.x * scale), y: Math.round(pet.y * scale), target: null, mode }
      restyle()
    },
    stop() {
      stopped = true
      clearTimeout(timer)
      cancelAnimationFrame(raf)
      host.removeEventListener('pointerdown', onPointerDown)
      document.removeEventListener('visibilitychange', onVisibility)
      motion.removeEventListener('change', wake)
      resize.disconnect()
      theme.disconnect()
      sprites?.release()
      layer.replaceChildren()
    },
  }
}
