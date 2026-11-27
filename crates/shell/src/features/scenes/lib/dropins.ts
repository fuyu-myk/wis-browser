/**
 * Drop-in scenes: `.wisscene` shaders and `.wisreel` text reels the user adds, kept by the shell
 * (`data/scene_files.rs`). Each draws like a built-in scene and is read only when shown; a shader follows the clock
 * at the time zone's place. A shader that fails its check or loses the GPU is skipped until its file changes.
 */

import { commands } from '@/bindings/commands'
import type { SceneFileContent, SceneFileInfo, ShaderScene } from '@/bindings/types'
import type { SceneEntry } from '@/features/scenes/lib/catalogue'
import type { SceneFrame, SceneRenderer, SceneSource } from '@/features/scenes/lib/renderer'
import type { Place } from '@/features/scenes/lib/sky'
import { errorMessage } from '@/lib/errors'

/** Mirrors `MAX_SCENE_FILE_BYTES` in the Rust core; larger files are refused before they are read. */
export const MAX_SHADER_BYTES = 64 * 1024
/** Mirrors `MAX_REEL_FILE_BYTES` in the Rust core. */
export const MAX_REEL_BYTES = 1024 * 1024
export const DROP_BACKDROP = 'linear-gradient(180deg, #1d2230 0%, #141823 60%, #0b0d13 100%)'
export const MAX_FRAME_MS = 50
const DROP_ID = /^drop-[0-9a-f]{12}$/
/** Error lines kept from a shader compiler's log. */
const ERROR_LINES = 3
const LOST = 'wis.scene-lost.'
const CHECKED = 'wis.scene-checked.'
const TEST_VIEW = { width: 1280, height: 800, hostWidth: 1280, hostHeight: 800, offsetX: 0, offsetY: 0 }

export function isDropSceneId(id: string): boolean {
  return DROP_ID.test(id)
}

export function shaderSource(scene: ShaderScene, place: Place): SceneSource {
  return { ramps: scene.ramps, glsl: scene.glsl, fine: scene.fine, time: { place } }
}

function stored(key: string): string | null {
  try {
    return window.localStorage.getItem(key)
  } catch {
    return null
  }
}

function store(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value)
  } catch {
    // Without storage the file is checked, or tried, again next time.
  }
}

/** Why this version of the file could not be drawn, or null. */
export function lostReason(file: SceneFileInfo): string | null {
  const [version, ...reason] = (stored(LOST + file.id) ?? '').split('\n')
  return version === file.version ? reason.join('\n') : null
}

export function markLost(file: SceneFileInfo, reason: string): void {
  store(LOST + file.id, `${file.version}\n${reason}`)
}

/** Whether this version of the file's shader was built and timed, when added or when first shown. */
export function wasChecked(file: SceneFileInfo): boolean {
  return stored(CHECKED + file.id) === file.version
}

export function markChecked(file: SceneFileInfo): void {
  store(CHECKED + file.id, file.version)
}

export function dropInEntry(file: SceneFileInfo): SceneEntry {
  return {
    id: file.id,
    name: file.name,
    backdrop: DROP_BACKDROP,
    load: async () => {
      const lost = lostReason(file)
      if (lost !== null) throw new Error(`${file.name} ${lost}`)
      const content = await commands.readSceneFile(file.id)
      if ('reel' in content) return (await import('@/features/scenes/scenes/reel')).reelSource(content.reel)
      if (!wasChecked(file)) {
        const problem = await shaderProblem(content.shader)
        if (problem) {
          markLost(file, problem)
          throw new Error(`${file.name} ${problem}`)
        }
        markChecked(file)
      }
      const { localPlace } = await import('@/features/scenes/lib/place')
      return shaderSource(content.shader, localPlace())
    },
    lost: () => markLost(file, 'stopped the graphics processor.'),
  }
}

export function contentName(content: SceneFileContent): string {
  return 'reel' in content ? content.reel.name : content.shader.name
}

/** A shader compiler's log with its line numbers counted in the scene's own file. */
export function inFileLines(log: string, offset: number): string {
  return log
    .replace(/^scene (shader|program): /, '')
    .split('\n')
    .filter((line) => line.trim())
    .slice(0, ERROR_LINES)
    .map((line) => line.replace(/^ERROR: 0:(\d+): ?/, (_, n: string) => {
      const at = Number(n) - offset
      return at >= 1 ? `line ${at}: ` : ''
    }))
    .join('\n')
}

/**
 * Milliseconds to draw a full-window frame, read back so the GPU has finished it; null if the GPU gave up. The
 * first frame also compiles the shader in the driver, so the second is timed.
 */
function frameMs(renderer: SceneRenderer, canvas: HTMLCanvasElement, frame: SceneFrame): number | null {
  const gl = canvas.getContext('webgl2')
  if (!gl) return null
  const pixel = new Uint8Array(4)
  let ms = 0
  for (const t of [0, 1]) {
    const start = performance.now()
    renderer.draw(t, TEST_VIEW, 0, frame)
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel)
    ms = performance.now() - start
    if (gl.isContextLost()) return null
  }
  return ms
}

/**
 * Why the scene cannot be kept, said after its name, or null when it can: its shader must build and draw a
 * frame in time. Throws when nothing can be built, as without WebGL2.
 */
export async function shaderProblem(scene: ShaderScene): Promise<string | null> {
  const { createRenderer, NO_CLOCK, SCENE_LINE_OFFSET } = await import('@/features/scenes/lib/renderer')
  const canvas = document.createElement('canvas')
  let renderer: SceneRenderer
  try {
    renderer = createRenderer(canvas, { ramps: scene.ramps, glsl: scene.glsl, fine: scene.fine }, { w: 7, h: 12 }, 1)
  } catch (err: unknown) {
    canvas.getContext('webgl2')?.getExtension('WEBGL_lose_context')?.loseContext()
    const message = errorMessage(err)
    if (!/^scene (shader|program): /.test(message)) throw err
    return `does not compile:\n${inFileLines(message, SCENE_LINE_OFFSET)}`
  }
  try {
    const ms = frameMs(renderer, canvas, { ...NO_CLOCK, now: Date.now() })
    if (ms === null) return 'stopped the graphics processor.'
    if (ms > MAX_FRAME_MS) return `takes ${Math.round(ms)} ms a frame, more than the ${MAX_FRAME_MS} ms a scene may.`
    return null
  } finally {
    renderer.dispose()
  }
}
