/**
 * Drop-in text reels: frames of plain text drawn one after another in one colour over one background, centred on
 * the window-wide grid. Each character becomes a glyph in the renderer's ramps, chosen by the brightness the cell
 * carries. The frame comes from the clock.
 */

import type { ReelScene } from '@/bindings/types'
import { sliceOf } from '@/features/scenes/lib/cells'
import type { SceneExtras, ScenePrepare } from '@/features/scenes/lib/renderer'

/** Glyphs after the space in one ramp: the renderer reads 64 brightness steps. */
const PER_RAMP = 63

export interface ReelGlyphs {
  /** Each a space, then up to 63 of the reel's characters in the order they first appear. */
  ramps: string[]
  /** Each character's ramp and the brightness byte that picks it there. */
  codes: Map<string, readonly [number, number]>
}

export function reelGlyphs(frames: readonly (readonly string[])[]): ReelGlyphs {
  const seen = new Set<string>()
  for (const lines of frames) for (const line of lines) for (const c of line) if (c !== ' ') seen.add(c)
  const chars = [...seen]
  const ramps = Array.from({ length: Math.max(1, Math.ceil(chars.length / PER_RAMP)) }, (_, r) => {
    return ' ' + chars.slice(r * PER_RAMP, (r + 1) * PER_RAMP).join('')
  })
  const codes = new Map<string, readonly [number, number]>()
  chars.forEach((c, i) => {
    const ramp = Math.floor(i / PER_RAMP), n = [...ramps[ramp]].length
    const step = Math.ceil((((i % PER_RAMP) + 1) * 64) / n)
    codes.set(c, [ramp, Math.round((step * 255) / 63)])
  })
  return { ramps, codes }
}

/** Columns and rows: the widest line and the tallest frame. A reel has too many lines to spread into one call. */
export function reelBox(frames: readonly (readonly string[])[]): [number, number] {
  let cols = 0, rows = 0
  for (const lines of frames) {
    rows = Math.max(rows, lines.length)
    for (const line of lines) {
      let width = 0
      for (const _ of line) width++
      cols = Math.max(cols, width)
    }
  }
  return [cols, rows]
}

export function frameIndex(now: number, fps: number, count: number, still: boolean): number {
  return still ? 0 : Math.floor((now * fps) / 1000) % count
}

function rgb(hex: string): number[] {
  return [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16) / 255)
}

/** The reel's prepare: R the ramp, G the brightness byte, A 255 where a character is. */
export function createReel(reel: ReelScene, glyphs: ReelGlyphs = reelGlyphs(reel.frames)): ScenePrepare {
  const { codes } = glyphs
  const [boxW, boxH] = reelBox(reel.frames)
  const mat = new Float32Array([...rgb(reel.colour), ...rgb(reel.background), 0, 0, 0])
  let buf = new Uint8Array(0), slice = new Uint8Array(0)
  let last: { key: string; out: SceneExtras } | null = null

  return (frame, field) => {
    const index = frameIndex(frame.now, reel.fps, reel.frames.length, frame.still)
    const key = `${index} ${field.grid} ${field.origin} ${field.size}`
    if (last?.key === key) return last.out
    const [cols, rows] = field.grid
    if (buf.length === cols * rows * 4) buf.fill(0)
    else buf = new Uint8Array(cols * rows * 4)
    const left = Math.floor((cols - boxW) / 2), top = Math.floor((rows - boxH) / 2)
    reel.frames[index].forEach((line, row) => {
      const y = top + row
      if (y < 0 || y >= rows) return
      let x = left
      for (const c of line) {
        const code = codes.get(c)
        if (code && x >= 0 && x < cols) {
          const o = (y * cols + x) * 4
          buf[o] = code[0]
          buf[o + 1] = code[1]
          buf[o + 3] = 255
        }
        x++
      }
    })
    const [w, h] = field.size, whole = w === cols && h === rows
    if (!whole && slice.length !== w * h * 4) slice = new Uint8Array(w * h * 4)
    last = { key, out: { cells: whole ? buf : sliceOf(buf, field, slice), mat, vec: [0, 0, 0, 0] } }
    return last.out
  }
}
