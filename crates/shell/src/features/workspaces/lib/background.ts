/** Pure helpers for workspace backgrounds (CSS generation + defaults). */

import type { Background, GradientSpec, ImageBackground, SceneBackground } from '@/bindings/types'
import { sceneById, type SceneOption } from '@/features/scenes/lib/catalogue'
import { DROP_BACKDROP, isDropSceneId } from '@/features/scenes/lib/dropins'

/** Hex stop colour (+ optional alpha byte) to rgba, with its alpha scaled
 * by the whole-gradient opacity factor. */
function stopColor(hex: string, factor: number): string {
  const r = parseInt(hex.slice(1, 3), 16)
  const g = parseInt(hex.slice(3, 5), 16)
  const b = parseInt(hex.slice(5, 7), 16)
  const a = hex.length === 9 ? parseInt(hex.slice(7, 9), 16) / 255 : 1
  return `rgba(${r}, ${g}, ${b}, ${(a * factor).toFixed(3)})`
}

/** CSS `linear-gradient(...)` for a gradient spec. */
export function gradientCss(spec: GradientSpec): string {
  const factor = Math.min(100, Math.max(0, spec.opacity ?? 100)) / 100
  const stops = spec.stops
    .map((s) => `${stopColor(s.color, factor)} ${s.position}%`)
    .join(', ')
  return `linear-gradient(${spec.angle}deg, ${stops})`
}

function dimLayer(percent: number): string {
  const dim = (Math.min(80, Math.max(0, percent)) / 100).toFixed(2)
  return `linear-gradient(rgba(0, 0, 0, ${dim}), rgba(0, 0, 0, ${dim}))`
}

/** Layered CSS background for a workspace background: gradients render
 * directly; images and scene backdrops sit under the dim overlay. */
export function backgroundCss(bg: Background): string | null {
  if ('gradient' in bg) return gradientCss(bg.gradient)
  if ('scene' in bg) {
    const backdrop = isDropSceneId(bg.scene.scene) ? DROP_BACKDROP : sceneById(bg.scene.scene)?.backdrop
    return backdrop ? `${dimLayer(bg.scene.dim)}, ${backdrop}` : null
  }
  return `${dimLayer(bg.image.dim)}, url("wis-asset://wallpaper/${bg.image.asset}")`
}

/**
 * `bg` with `choice` picked for `option` of its scene. The default is kept as no pick, and the
 * picks of scenes this build lacks are dropped.
 */
export function withSceneOption(bg: SceneBackground, option: SceneOption, choice: string): SceneBackground {
  const others = Object.entries(bg.options?.[bg.scene] ?? {}).filter(([id]) => id !== option.id)
  const picks = choice === option.choices[0]?.id ? others : [...others, [option.id, choice]]
  const scenes = Object.entries(bg.options ?? {}).filter(([scene]) => scene !== bg.scene && sceneById(scene))
  const own = picks.length ? [[bg.scene, Object.fromEntries(picks)]] : []
  return { ...bg, options: Object.fromEntries([...scenes, ...own]) }
}

/** background-size / background-repeat for an image fit. */
export function fitCss(fit: ImageBackground['fit']): { size: string; repeat: string } {
  if (fit === 'contain') return { size: 'contain', repeat: 'no-repeat' }
  if (fit === 'tile') return { size: 'auto', repeat: 'repeat' }
  return { size: 'cover', repeat: 'no-repeat' }
}

/** Seed shown when a workspace first opens the gradient editor. */
export function defaultGradient(dark: boolean): GradientSpec {
  return dark
    ? {
        angle: 160,
        opacity: 100,
        stops: [
          { color: '#1a1730', position: 0 },
          { color: '#14182e', position: 45 },
          { color: '#0f0f12', position: 100 },
        ],
      }
    : {
        angle: 160,
        opacity: 100,
        stops: [
          { color: '#efe7ff', position: 0 },
          { color: '#dde2ff', position: 40 },
          { color: '#f7f6f3', position: 100 },
        ],
      }
}
