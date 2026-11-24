/** Painting frames on the launchpad: every cell a rounded square in its part's colour. */

import { colourOf, type Coat, type Role } from '@/features/launchpad-pet/lib/coats'
import type { Frame } from '@/features/launchpad-pet/lib/frames'

export interface Paint {
  /** Cell size in CSS pixels. */
  cell: number
  outline: boolean
}

export function paintFrame(
  g: CanvasRenderingContext2D,
  coat: Coat,
  frame: Frame,
  x: number,
  y: number,
  flip: boolean,
  paint: Paint,
  alpha = 1,
): void {
  const { cell } = paint
  const gap = Math.max(0.6, cell * 0.14), r = cell * 0.24, w = frame[0]?.length ?? 0
  g.globalAlpha = alpha
  g.lineWidth = 0.6
  g.strokeStyle = 'rgba(15,17,23,0.3)'
  for (let row = 0; row < frame.length; row++) {
    const line = frame[row]
    for (let col = 0; col < w; col++) {
      const role = line[col]
      if (role === '.') continue
      const cx = x + (flip ? w - 1 - col : col) * cell, cy = y + row * cell
      g.fillStyle = colourOf(coat, role as Role)
      g.beginPath()
      g.roundRect(cx + gap / 2, cy + gap / 2, cell - gap, cell - gap, r)
      g.fill()
      if (paint.outline) g.stroke()
    }
  }
  g.globalAlpha = 1
}

/** The head end of a frame: the middle of the highest lit cells in its front 60%. */
export function headCell(frame: Frame, flip: boolean): { x: number; y: number } {
  const w = frame[0]?.length ?? 0, from = Math.floor(w * 0.4)
  for (let y = 0; y < frame.length; y++) {
    const lit: number[] = []
    for (let x = from; x < w; x++) if (frame[y][x] !== '.') lit.push(x)
    if (lit.length) {
      const mid = lit[Math.floor(lit.length / 2)]
      return { x: flip ? w - 1 - mid : mid, y }
    }
  }
  return { x: 0, y: 0 }
}
