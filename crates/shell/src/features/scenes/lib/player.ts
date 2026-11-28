/**
 * Plays a scene on the launchpad. Frames are timed by a timer, at about
 * 15 a second. The loop stops while the window is hidden or the pane has
 * no size, and under Reduce Motion one still frame is drawn instead.
 */

import {
  createRenderer, NO_CLOCK, type SceneFrame, type SceneRenderer, type SceneSource, type SceneView,
} from '@/features/scenes/lib/renderer'
import type { SceneWeather } from '@/bindings/types'
import { clockFor, type SceneTime } from '@/features/scenes/lib/sky'
import { motionStill } from '@/lib/motion'

const FRAME_MS = 66
/** CSS pixels. */
const CELL = { w: 7, h: 12 }
/** The moment shown under Reduce Motion. */
const STILL_T = 40
/** Scene time wraps, so the shader's numbers stay precise however long the window is open. */
const PERIOD_S = 10_800

export interface SceneHandle {
  /** 0 to 1. */
  setDim(dim: number): void
  setOpts(opts: SceneOpts): void
  /** Live weather at the place, or null to keep to the seasons. */
  setWeather(weather: SceneWeather | null): void
  stop(): void
}

export interface SceneOpts {
  live: readonly number[]
  still: readonly number[]
}

interface SceneSetup {
  /** The box the scene fills. Holds the canvas, which is replaced whenever the renderer is rebuilt. */
  layer: HTMLElement
  /** The area the whole scene spans, of which the layer shows its part; null when the layer is the whole scene. */
  host: HTMLElement | null
  scene: SceneSource
  dim: number
  /** One frame only, as under Reduce Motion. */
  still?: boolean
  time?: SceneTime
  opts?: SceneOpts
  /** The GPU dropped the scene's context. */
  onLost?: () => void
}

function sameValues(a: readonly number[], b: readonly number[]): boolean {
  return a.length === b.length && a.every((v, i) => v === b[i])
}

function viewOf(layer: HTMLElement, host: HTMLElement | null): SceneView | null {
  const r = layer.getBoundingClientRect()
  if (r.width === 0 || r.height === 0) return null
  const h = (host ?? layer).getBoundingClientRect()
  return {
    width: r.width,
    height: r.height,
    hostWidth: Math.max(h.width, r.width),
    hostHeight: Math.max(h.height, r.height),
    offsetX: r.left - h.left,
    offsetY: r.top - h.top,
  }
}

export function startScene(setup: SceneSetup): SceneHandle {
  const { layer, host, scene } = setup
  const motion = window.matchMedia('(prefers-reduced-motion: reduce)')
  /** Reduce Motion, from macOS or from the app's own Motion setting. */
  const still = () => setup.still === true || motion.matches || motionStill()
  let dim = setup.dim
  let opts = setup.opts
  let weather: SceneWeather | null = null
  let view = viewOf(layer, host)
  let renderer: SceneRenderer | null = null
  let canvas: HTMLCanvasElement | null = null
  let dpr = window.devicePixelRatio
  /** Fires when the window moves to a display of another density. */
  let density: MediaQueryList | null = null
  let timer = 0, raf = 0, stopped = false, failed = false

  function teardown(): void {
    renderer?.dispose()
    renderer = null
    canvas?.remove()
    canvas = null
  }

  function watchDensity(): void {
    density?.removeEventListener('change', wake)
    density = window.matchMedia(`(resolution: ${dpr}dppx)`)
    density.addEventListener('change', wake)
  }

  function build(): SceneRenderer | null {
    dpr = window.devicePixelRatio
    watchDensity()
    const next = document.createElement('canvas')
    next.addEventListener('webglcontextlost', () => {
      if (next !== canvas) return
      failed = true
      next.classList.remove('on')
      setup.onLost?.()
    })
    layer.replaceChildren(next)
    try {
      canvas = next
      return createRenderer(next, scene, CELL, dpr)
    } catch (err) {
      // eslint-disable-next-line no-console
      console.warn('launchpad scene', err)
      failed = true
      next.getContext('webgl2')?.getExtension('WEBGL_lose_context')?.loseContext()
      teardown()
      return null
    }
  }

  /** Animation time and clock for this frame; a timed scene's still is its own moment of the year. */
  function moment(now: number, isStill: boolean): [number, SceneFrame] {
    const { time } = setup, values = (isStill ? opts?.still : opts?.live) ?? NO_CLOCK.opts
    const wall = Date.now(), extra = { opts: values, now: wall, still: isStill, weather: isStill ? null : weather }
    if (!time) return [isStill ? STILL_T : (now / 1000) % PERIOD_S, { ...NO_CLOCK, ...extra }]
    const t = isStill ? (time.still?.t ?? STILL_T) : (now / 1000) % PERIOD_S
    return [t, { ...clockFor(time, wall, isStill), ...extra }]
  }

  function frame(now: number): void {
    raf = 0
    view = viewOf(layer, host)
    if (stopped || failed || !view) return
    if (renderer && window.devicePixelRatio !== dpr) teardown()
    renderer ??= build()
    if (!renderer || !canvas) return
    const [t, clock] = moment(now, still())
    renderer.draw(t, view, dim, clock)
    canvas.classList.add('on')
    schedule()
  }

  function schedule(): void {
    clearTimeout(timer)
    if (stopped || failed || document.hidden || !view || still()) return
    timer = window.setTimeout(() => { raf = requestAnimationFrame(frame) }, FRAME_MS)
  }

  function wake(): void {
    clearTimeout(timer)
    if (!raf && !stopped && !failed && !document.hidden) raf = requestAnimationFrame(frame)
  }

  const resize = new ResizeObserver(() => { view = viewOf(layer, host); wake() })
  const onVisibility = () => {
    if (!document.hidden) return wake()
    clearTimeout(timer)
    cancelAnimationFrame(raf)
    raf = 0
  }
  const motionClass = new MutationObserver(wake)

  resize.observe(layer)
  if (host) resize.observe(host)
  document.addEventListener('visibilitychange', onVisibility)
  motion.addEventListener('change', wake)
  motionClass.observe(document.body, { attributes: true, attributeFilter: ['class'] })
  wake()

  return {
    setDim(next) {
      if (next === dim) return
      dim = next
      wake()
    },
    setWeather(next) {
      if (next === weather) return
      weather = next
      wake()
    },
    setOpts(next) {
      if (opts && sameValues(next.live, opts.live) && sameValues(next.still, opts.still)) return
      opts = next
      wake()
    },
    stop() {
      stopped = true
      clearTimeout(timer)
      cancelAnimationFrame(raf)
      resize.disconnect()
      document.removeEventListener('visibilitychange', onVisibility)
      motion.removeEventListener('change', wake)
      motionClass.disconnect()
      density?.removeEventListener('change', wake)
      teardown()
    },
  }
}
