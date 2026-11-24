/**
 * A coat's frames as images. Swapping an image costs WebKit's GPU process
 * about half what redrawing a canvas does, so each frame is painted once,
 * here, and the animal is shown by swapping between them.
 */

import type { Pose } from '@/features/launchpad-pet/lib/behaviour'
import type { Coat } from '@/features/launchpad-pet/lib/coats'
import { framesOf, type Frame } from '@/features/launchpad-pet/lib/frames'
import { paintFrame } from '@/features/launchpad-pet/lib/paint'

export interface Sprites {
  /** Object URLs, by pose and frame index. */
  urls: Readonly<Record<Pose, readonly string[]>>
  /** CSS pixels. */
  width: number
  height: number
  release(): void
}

function encode(coat: Coat, frame: Frame, cell: number, outline: boolean, dpr: number): Promise<string> {
  const canvas = document.createElement('canvas')
  canvas.width = Math.round((frame[0]?.length ?? 0) * cell * dpr)
  canvas.height = Math.round(frame.length * cell * dpr)
  const g = canvas.getContext('2d')
  if (!g) return Promise.reject(new Error('no 2d context'))
  g.scale(dpr, dpr)
  paintFrame(g, coat, frame, 0, 0, false, { cell, outline })
  return new Promise((resolve, reject) => {
    canvas.toBlob((blob) => (blob ? resolve(URL.createObjectURL(blob)) : reject(new Error('could not encode a frame'))))
  })
}

export async function spritesOf(coat: Coat, cell: number, outline: boolean, dpr: number): Promise<Sprites> {
  const frames = framesOf(coat)
  const poses = Object.keys(frames) as Pose[]
  const made: string[] = []
  try {
    const urls = Object.fromEntries(
      await Promise.all(
        poses.map(async (pose) => {
          const list = await Promise.all(frames[pose].map((f) => encode(coat, f, cell, outline, dpr)))
          made.push(...list)
          return [pose, list] as const
        }),
      ),
    ) as Record<Pose, string[]>
    const sit = frames.sit[0]
    return {
      urls,
      width: (sit[0]?.length ?? 0) * cell,
      height: sit.length * cell,
      release: () => made.forEach((u) => URL.revokeObjectURL(u)),
    }
  } catch (err) {
    made.forEach((u) => URL.revokeObjectURL(u))
    throw err
  }
}
