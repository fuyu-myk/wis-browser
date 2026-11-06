// Growing an HTML card set to fit its content.

import type { Box, CanvasCard, CanvasDoc } from '@/features/canvas/lib/canvas'
import { fitFrames } from '@/features/canvas/lib/canvasLayout'

export interface SizeReport {
  w: number
  h: number
  vw: number
  vh: number
}

export interface FitGuard {
  vw: number
  vh: number
  grewW: number
  grewH: number
  stuckW: boolean
  stuckH: boolean
}

export const FREE_GUARD: FitGuard = { vw: Number.NaN, vh: Number.NaN, grewW: 0, grewH: 0, stuckW: false, stuckH: false }

const size = (n: unknown): n is number => typeof n === 'number' && Number.isFinite(n) && n >= 0

/** A frame's size message, or null for anything else or a frame with no room. */
export function readSizeReport(data: unknown): SizeReport | null {
  if (typeof data !== 'object' || data === null) return null
  const { wisCard, w, h, vw, vh } = data as Record<string, unknown>
  if (wisCard !== 'size' || !size(w) || !size(h) || !size(vw) || !size(vh) || vw === 0 || vh === 0) return null
  return { w, h, vw, vh }
}

interface Side {
  grow: number
  grew: number
  stuck: boolean
}

function side(overflow: number, resized: boolean, grew: number, stuck: boolean): Side {
  if (stuck) return { grow: 0, grew, stuck }
  if (overflow <= 0) return { grow: 0, grew: 0, stuck }
  if (resized && grew > 0 && overflow >= grew - 1) return { grow: 0, grew, stuck: true }
  const grow = Math.ceil(overflow)
  return { grow, grew: grow, stuck }
}

/** How far a fitted card grows for a report, and what to judge the next by. */
export function growth(report: SizeReport, guard: FitGuard): { dw: number; dh: number; guard: FitGuard } {
  const across = side(report.w - report.vw, report.vw !== guard.vw, guard.grewW, guard.stuckW)
  const down = side(report.h - report.vh, report.vh !== guard.vh, guard.grewH, guard.stuckH)
  return {
    dw: across.grow,
    dh: down.grow,
    guard: {
      vw: report.vw,
      vh: report.vh,
      grewW: across.grew,
      grewH: down.grew,
      stuckW: across.stuck,
      stuckH: down.stuck,
    },
  }
}

/** With fit all on, frames grow to keep holding the cards that grew between
 *  `before` and `after`. */
export function holdGrown(before: CanvasDoc, after: CanvasDoc, heightOf: (card: CanvasCard) => number): CanvasDoc {
  if (!after.fitAll || before === after) return after
  const was = new Map(before.cards.map((c) => [c.id, c]))
  const grown = new Map<string, Box>()
  const placed: (Box & { id: string })[] = []
  for (const card of after.cards) {
    const old = was.get(card.id)
    if (!old || (old.w === card.w && old.h === card.h)) continue
    grown.set(card.id, { x: card.x, y: card.y, w: card.w, h: heightOf(card) })
    placed.push({ id: old.id, x: old.x, y: old.y, w: old.w, h: heightOf(old) })
  }
  if (grown.size === 0) return after
  const frames = fitFrames(after.frames, placed, grown)
  return frames === after.frames ? after : { ...after, frames: [...frames] }
}
