/**
 * Draws an ASCII scene with WebGL2 in two passes. The scene's GLSL runs once
 * per character cell into two small textures: the glyph's colour, ramp and
 * brightness, and the colour behind it. The glyph pass then draws each cell's
 * character from a glyph atlas drawn once at startup, over the backdrop
 * blended smoothly between cells. The GPU does all the per-frame work.
 *
 * The grid spans the whole content area, so panes side by side each draw
 * their own slice of one scene.
 *
 * A scene with sharp shapes asks for a finer backdrop: one more pass draws
 * only the backdrop, several samples to a cell, so edges land within part
 * of a cell instead of blurring across a whole one.
 */

import { PRELUDE } from '@/features/scenes/lib/prelude'
import type { SceneWeather } from '@/bindings/types'
import type { SceneClock, SceneTime } from '@/features/scenes/lib/sky'

export interface SceneSource {
  /** Up to four ramps of glyphs from faint to bright; each starts with a space. */
  ramps: readonly string[]
  /**
   * Defines `vec4 scene(vec2 cell, vec2 grid, float t, inout int ramp, inout vec3 back)`: the glyph's colour,
   * its brightness in `a` (which picks the glyph from the ramp), and in `back` the colour behind it. It may read
   * `uHour`, `uYear`, `uSun` and `uOpts` (see `SceneFrame`), and, with a finer backdrop, `gSub` and `uFine`.
   */
  glsl: string
  /** Backdrop samples per cell side. Above 1, scene() also runs that many times squared per cell for the backdrop. */
  fine?: number
  /**
   * For built-in scenes that place things in JavaScript: makes, once per renderer, what runs before each frame.
   * Its cells reach the GLSL as `uCells` (texel 0, 0 is the pane's top-left cell), with `uMat` and `uVec`.
   */
  prepare?: () => ScenePrepare
  /** A clock the scene brings with it, as a drop-in does: the time zone's. */
  time?: SceneTime
}

/** The clock and options a scene draws with. */
export interface SceneFrame extends SceneClock {
  /** Four option values, 0 to 1. */
  opts: readonly number[]
  /** Milliseconds since the epoch. */
  now: number
  /** One frame only, as under Reduce Motion. */
  still: boolean
  /** Live weather at the scene's place, or none to keep to its seasons. */
  weather?: SceneWeather | null
}

/** For scenes that follow no clock. */
export const NO_CLOCK: SceneFrame = { hour: 0, year: 0, sun: [0, 0], opts: [0, 0, 0, 0], now: 0, still: false }

/** What a scene's own code adds to a frame. */
export interface SceneExtras {
  /** RGBA for each of the pane's cells, row by row from the top. */
  cells: Uint8Array
  /** Column-major. */
  mat: Float32Array
  vec: readonly number[]
}

export type ScenePrepare = (frame: SceneFrame, field: Field) => SceneExtras

/** Where a pane sits in the content area, in CSS pixels. */
export interface SceneView {
  width: number
  height: number
  hostWidth: number
  hostHeight: number
  offsetX: number
  offsetY: number
}

export interface SceneRenderer {
  /** Draws one frame at `t` seconds, darkened by `dim` (0 to 1). */
  draw(t: number, view: SceneView, dim: number, frame?: SceneFrame): void
  dispose(): void
}

/** The pane's cells within the content area's grid: the whole grid, the first cell, and how many. */
export interface Field {
  grid: [number, number]
  origin: [number, number]
  size: [number, number]
}

function span(offset: number, length: number, cell: number, cells: number): [number, number] {
  const first = Math.min(Math.max(0, Math.floor(offset / cell)), cells - 1)
  const end = Math.min(cells, Math.ceil((offset + length) / cell))
  return [first, Math.max(1, end - first)]
}

/** `cw` and `ch` are device pixels. */
export function fieldOf(view: SceneView, cw: number, ch: number, dpr: number): Field {
  const gw = Math.max(1, Math.ceil((view.hostWidth * dpr) / cw)), gh = Math.max(1, Math.ceil((view.hostHeight * dpr) / ch))
  const [x, cols] = span(view.offsetX * dpr, view.width * dpr, cw, gw)
  const [y, rows] = span(view.offsetY * dpr, view.height * dpr, ch, gh)
  return { grid: [gw, gh], origin: [x, y], size: [cols, rows] }
}

export interface CellSize {
  w: number
  h: number
}

const VERTEX = `#version 300 es
in vec2 aPos;
void main() { gl_Position = vec4(aPos, 0.0, 1.0); }`

const FIELD = (glsl: string) => `#version 300 es
precision highp float;
uniform vec2 uGrid;
uniform vec2 uOrigin;
uniform float uRows;
uniform float uTime;
uniform float uHour;
uniform float uYear;
uniform vec2 uSun;
uniform vec4 uOpts;
uniform float uFine;
uniform sampler2D uCells;
uniform mat3 uMat;
uniform vec4 uVec;
uniform vec4 uWeather;
uniform float uStorm;
vec2 gSub = vec2(0.0);
layout(location = 0) out vec4 outGlyph;
layout(location = 1) out vec4 outBack;
${PRELUDE}
${glsl}
void main() {
  ivec2 at = ivec2(int(gl_FragCoord.x), int(uRows * uFine) - 1 - int(gl_FragCoord.y));
  int fine = int(uFine + 0.5);
  ivec2 inCell = at / fine;
  vec2 cell = uOrigin + vec2(inCell);
  gSub = (vec2(at - inCell * fine) + 0.5) / uFine - 0.5;
  int ramp = 0;
  vec3 back = vec3(0.0);
  vec4 c = scene(cell, uGrid, uTime, ramp, back);
  float code = float(clamp(ramp, 0, 3)) * 64.0 + floor(clamp(c.a, 0.0, 1.0) * 63.0 + 0.5);
  outGlyph = vec4(clamp(c.rgb, 0.0, 1.0), code / 255.0);
  outBack = vec4(clamp(back, 0.0, 1.0), 1.0);
}`

const GLYPHS = `#version 300 es
precision highp float;
uniform sampler2D uField;
uniform sampler2D uBack;
uniform sampler2D uAtlas;
uniform vec2 uCell;
uniform vec2 uOffset;
uniform vec2 uOrigin;
uniform vec2 uSize;
uniform float uCanvasH;
uniform vec4 uRampLen;
uniform float uAtlasCols;
uniform float uDim;
out vec4 outColor;
void main() {
  vec2 at = (vec2(gl_FragCoord.x, uCanvasH - gl_FragCoord.y) + uOffset) / uCell;
  vec2 local = at - uOrigin;
  vec2 cell = clamp(floor(local), vec2(0.0), uSize - 1.0);
  vec4 f = texelFetch(uField, ivec2(int(cell.x), int(uSize.y - 1.0 - cell.y)), 0);
  float code = floor(f.a * 255.0 + 0.5);
  float row = floor(code / 64.0);
  int ramp = int(row);
  float n = uRampLen[ramp];
  float glyph = floor((code - row * 64.0) / 64.0 * n);
  vec2 uv = (vec2(glyph, row) + fract(at)) / vec2(uAtlasCols, 4.0);
  float ink = glyph > 0.0 ? texture(uAtlas, uv).a : 0.0;
  vec3 back = texture(uBack, vec2(local.x, uSize.y - local.y) / uSize).rgb;
  outColor = vec4(mix(back, f.rgb, ink) * (1.0 - uDim), 1.0);
}`

/** Lines of the field shader before a scene's own GLSL, to give its compile errors the scene's line numbers. */
export const SCENE_LINE_OFFSET = FIELD('\u0000').split('\n').findIndex((line) => line.includes('\u0000'))

function compile(gl: WebGL2RenderingContext, type: number, source: string): WebGLShader {
  const shader = gl.createShader(type)
  if (!shader) throw new Error('could not create a shader')
  gl.shaderSource(shader, source)
  gl.compileShader(shader)
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    const log = gl.getShaderInfoLog(shader) ?? 'unknown error'
    gl.deleteShader(shader)
    throw new Error(`scene shader: ${log}`)
  }
  return shader
}

function program(gl: WebGL2RenderingContext, fragment: string): WebGLProgram {
  const p = gl.createProgram()
  if (!p) throw new Error('could not create a program')
  const vs = compile(gl, gl.VERTEX_SHADER, VERTEX), fs = compile(gl, gl.FRAGMENT_SHADER, fragment)
  gl.attachShader(p, vs)
  gl.attachShader(p, fs)
  gl.bindAttribLocation(p, 0, 'aPos')
  gl.linkProgram(p)
  gl.deleteShader(vs)
  gl.deleteShader(fs)
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(`scene program: ${gl.getProgramInfoLog(p) ?? ''}`)
  return p
}

/** Every ramp's glyphs, white on clear, one row per ramp, at the cell's device size. */
function atlas(ramps: readonly string[], cw: number, ch: number): { canvas: HTMLCanvasElement; cols: number } {
  const cols = Math.max(...ramps.map((r) => [...r].length), 1)
  const canvas = document.createElement('canvas')
  canvas.width = cols * cw
  canvas.height = 4 * ch
  const g = canvas.getContext('2d')
  if (!g) throw new Error('no 2d context for the glyph atlas')
  g.fillStyle = '#fff'
  g.textAlign = 'center'
  g.textBaseline = 'middle'
  g.font = `500 ${Math.round(ch * 0.82)}px ui-monospace, Menlo, monospace`
  ramps.slice(0, 4).forEach((ramp, row) => [...ramp].forEach((glyph, col) => g.fillText(glyph, (col + 0.5) * cw, (row + 0.55) * ch)))
  return { canvas, cols }
}

export function createRenderer(canvas: HTMLCanvasElement, scene: SceneSource, cell: CellSize, dpr: number): SceneRenderer {
  const context = canvas.getContext('webgl2', { alpha: false, antialias: false, depth: false, stencil: false, preserveDrawingBuffer: false })
  if (!context) throw new Error('WebGL2 is not available')
  const gl: WebGL2RenderingContext = context
  const field = program(gl, FIELD(scene.glsl))
  const glyphs = program(gl, GLYPHS)
  const quad = gl.createBuffer()
  gl.bindBuffer(gl.ARRAY_BUFFER, quad)
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW)
  gl.enableVertexAttribArray(0)
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0)

  const cw = Math.max(1, Math.round(cell.w * dpr)), ch = Math.max(1, Math.round(cell.h * dpr))
  const glyphAtlas = atlas(scene.ramps, cw, ch)
  const atlasTex = gl.createTexture()
  gl.activeTexture(gl.TEXTURE1)
  gl.bindTexture(gl.TEXTURE_2D, atlasTex)
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, glyphAtlas.canvas)
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST)
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST)

  const fieldTex = gl.createTexture()
  const backTex = gl.createTexture()
  const fbo = gl.createFramebuffer()
  const fine = Math.max(1, Math.min(4, Math.round(scene.fine ?? 1)))
  const fineTex = fine > 1 ? gl.createTexture() : null
  const fineFbo = fine > 1 ? gl.createFramebuffer() : null
  const prepare = scene.prepare?.() ?? null
  const cellsTex = prepare ? gl.createTexture() : null
  let shown: SceneExtras | null = null
  let cols = 0, rows = 0

  const at = (p: WebGLProgram, names: readonly string[]) =>
    Object.fromEntries(names.map((n) => [n, gl.getUniformLocation(p, n)])) as Record<string, WebGLUniformLocation | null>
  const fu = at(field, [
    'uGrid', 'uOrigin', 'uRows', 'uTime', 'uHour', 'uYear', 'uSun', 'uOpts', 'uFine', 'uCells', 'uMat', 'uVec',
    'uWeather', 'uStorm',
  ])
  const gu = at(glyphs, ['uField', 'uAtlas', 'uBack', 'uCell', 'uOffset', 'uOrigin', 'uSize', 'uCanvasH', 'uDim', 'uRampLen', 'uAtlasCols'])
  const lens = [0, 1, 2, 3].map((i) => Math.max(1, [...(scene.ramps[i] ?? ' ')].length))

  function resize(view: SceneView, size: [number, number]): void {
    const w = Math.max(1, Math.round(view.width * dpr)), h = Math.max(1, Math.round(view.height * dpr))
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h }
    const [gw, gh] = size
    if (gw === cols && gh === rows) return
    cols = gw
    rows = gh
    shown = null
    const textures = [
      [fieldTex, gl.NEAREST, 1], [backTex, gl.LINEAR, 1], [fineTex, gl.LINEAR, fine], [cellsTex, gl.NEAREST, 1],
    ] as const
    for (const [tex, filter, scale] of textures) {
      if (!tex) continue
      gl.activeTexture(gl.TEXTURE0)
      gl.bindTexture(gl.TEXTURE_2D, tex)
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gw * scale, gh * scale, 0, gl.RGBA, gl.UNSIGNED_BYTE, null)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo)
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, fieldTex, 0)
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT1, gl.TEXTURE_2D, backTex, 0)
    gl.drawBuffers([gl.COLOR_ATTACHMENT0, gl.COLOR_ATTACHMENT1])
    if (fineFbo) {
      gl.bindFramebuffer(gl.FRAMEBUFFER, fineFbo)
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT1, gl.TEXTURE_2D, fineTex, 0)
      gl.drawBuffers([gl.NONE, gl.COLOR_ATTACHMENT1])
    }
  }

  return {
    draw(t, view, dim, frame = NO_CLOCK) {
      const pane = fieldOf(view, cw, ch, dpr)
      const { grid, origin, size } = pane
      resize(view, size)
      gl.bindFramebuffer(gl.FRAMEBUFFER, fbo)
      gl.viewport(0, 0, cols, rows)
      gl.useProgram(field)
      const extras = prepare?.(frame, pane)
      if (extras && extras !== shown) {
        shown = extras
        gl.activeTexture(gl.TEXTURE3)
        gl.bindTexture(gl.TEXTURE_2D, cellsTex)
        gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, cols, rows, gl.RGBA, gl.UNSIGNED_BYTE, extras.cells)
        gl.uniform1i(fu.uCells, 3)
        gl.uniformMatrix3fv(fu.uMat, false, extras.mat)
        gl.uniform4f(fu.uVec, extras.vec[0] ?? 0, extras.vec[1] ?? 0, extras.vec[2] ?? 0, extras.vec[3] ?? 0)
      }
      gl.uniform2f(fu.uGrid, grid[0], grid[1])
      gl.uniform2f(fu.uOrigin, origin[0], origin[1])
      gl.uniform1f(fu.uRows, rows)
      gl.uniform1f(fu.uTime, t)
      gl.uniform1f(fu.uHour, frame.hour)
      gl.uniform1f(fu.uYear, frame.year)
      gl.uniform2f(fu.uSun, frame.sun[0], frame.sun[1])
      gl.uniform4f(fu.uOpts, frame.opts[0] ?? 0, frame.opts[1] ?? 0, frame.opts[2] ?? 0, frame.opts[3] ?? 0)
      const w = frame.weather
      gl.uniform4f(fu.uWeather, w ? w.cloud : -1, w?.fog ?? 0, w?.rain ?? 0, w?.snow ?? 0)
      gl.uniform1f(fu.uStorm, w?.storm ?? 0)
      gl.uniform1f(fu.uFine, 1)
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
      if (fineFbo) {
        gl.bindFramebuffer(gl.FRAMEBUFFER, fineFbo)
        gl.viewport(0, 0, cols * fine, rows * fine)
        gl.uniform1f(fu.uFine, fine)
        gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
      }

      gl.bindFramebuffer(gl.FRAMEBUFFER, null)
      gl.viewport(0, 0, canvas.width, canvas.height)
      gl.useProgram(glyphs)
      gl.activeTexture(gl.TEXTURE0)
      gl.bindTexture(gl.TEXTURE_2D, fieldTex)
      gl.uniform1i(gu.uField, 0)
      gl.activeTexture(gl.TEXTURE1)
      gl.bindTexture(gl.TEXTURE_2D, atlasTex)
      gl.uniform1i(gu.uAtlas, 1)
      gl.activeTexture(gl.TEXTURE2)
      gl.bindTexture(gl.TEXTURE_2D, fineTex ?? backTex)
      gl.uniform1i(gu.uBack, 2)
      gl.uniform2f(gu.uCell, cw, ch)
      gl.uniform2f(gu.uOffset, view.offsetX * dpr, view.offsetY * dpr)
      gl.uniform2f(gu.uOrigin, origin[0], origin[1])
      gl.uniform2f(gu.uSize, cols, rows)
      gl.uniform1f(gu.uCanvasH, canvas.height)
      gl.uniform1f(gu.uDim, Math.min(1, Math.max(0, dim)))
      gl.uniform4f(gu.uRampLen, lens[0], lens[1], lens[2], lens[3])
      gl.uniform1f(gu.uAtlasCols, glyphAtlas.cols)
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
    },
    dispose() {
      canvas.width = 1
      canvas.height = 1
      gl.deleteProgram(field)
      gl.deleteProgram(glyphs)
      gl.deleteTexture(fieldTex)
      gl.deleteTexture(backTex)
      gl.deleteTexture(atlasTex)
      if (fineTex) gl.deleteTexture(fineTex)
      if (cellsTex) gl.deleteTexture(cellsTex)
      gl.deleteFramebuffer(fbo)
      if (fineFbo) gl.deleteFramebuffer(fineFbo)
      gl.deleteBuffer(quad)
      gl.getExtension('WEBGL_lose_context')?.loseContext()
    },
  }
}
