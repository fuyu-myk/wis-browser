/**
 * Adds pasted, dropped or picked images to the open canvas: each is scaled to
 * `MAX_IMAGE_SIDE`, given a preview when large, stored by Rust and placed as a
 * card, all in one undo step.
 */

import { useCallback, useRef, useState, type MutableRefObject } from 'react'

import type { CanvasDoc, CardImage } from '@/features/canvas/lib/canvas'
import type { CanvasChannel } from '@/features/canvas/lib/canvasChannel'
import {
  addCards,
  addedText,
  imageCards,
  imageName,
  isImageFile,
  MAX_IMAGE_BYTES,
  MAX_IMAGE_SIDE,
  MAX_IMAGES,
  MAX_PREVIEW_BYTES,
  PREVIEW_SIDE,
  scaled,
  type Placed,
} from '@/features/canvas/lib/canvasImages'

import type { SurfaceHandle } from '@/features/canvas/components/CanvasSurface'
import { readBase64 } from '@/features/canvas/components/dom'

const KEPT = new Set(['image/png', 'image/jpeg', 'image/gif', 'image/webp'])
const PHOTOS = new Set(['image/jpeg', 'image/heic', 'image/heif'])
const JPEG_QUALITY = 0.9
const NOTICE_MS = 4000
const UNSUPPORTED = 'Canvases show PNG, JPEG, GIF, WebP and HEIC images.'
const TOO_LARGE = 'That image is too large for a canvas.'
const STILL = 'GIFs over 2560 px or 16 MB are added as still images.'

type Size = { w: number; h: number }

async function encode(bitmap: ImageBitmap, size: Size, type: string): Promise<Blob> {
  const canvas = new OffscreenCanvas(size.w, size.h)
  const g = canvas.getContext('2d')
  if (!g) throw new Error('Wis could not resize that image.')
  g.imageSmoothingQuality = 'high'
  g.drawImage(bitmap, 0, 0, size.w, size.h)
  return canvas.convertToBlob(type === 'image/jpeg' ? { type, quality: JPEG_QUALITY } : { type })
}

/** The image as stored: its own bytes when they fit, else scaled; photos stay JPEG, the rest PNG. */
type Prepared = { data: string; preview?: string; still: boolean; animated: boolean } & Size

async function prepare(file: Blob): Promise<Prepared> {
  const bitmap = await createImageBitmap(file).catch(() => {
    throw new Error(UNSUPPORTED)
  })
  try {
    const size = scaled(bitmap.width, bitmap.height, MAX_IMAGE_SIDE)
    const type = PHOTOS.has(file.type) ? 'image/jpeg' : 'image/png'
    const kept = KEPT.has(file.type) && size.w === bitmap.width && file.size <= MAX_IMAGE_BYTES
    const full = kept ? file : await encode(bitmap, size, type)
    if (full.size > MAX_IMAGE_BYTES) throw new Error(TOO_LARGE)
    const wantsPreview = Math.max(size.w, size.h) > PREVIEW_SIDE
    const small = wantsPreview ? await encode(bitmap, scaled(size.w, size.h, PREVIEW_SIDE), type) : null
    const preview = small && small.size <= MAX_PREVIEW_BYTES ? await readBase64(small) : undefined
    const gif = file.type === 'image/gif'
    const data = await readBase64(full)
    return { data, ...(preview ? { preview } : {}), still: !kept && gif, animated: kept && gif, ...size }
  } finally {
    bitmap.close()
  }
}

/** Stores an image as its cards show it; `still` when a moving GIF had to be stilled. */
export async function storeImage(channel: CanvasChannel, file: Blob): Promise<{ image: CardImage; still: boolean }> {
  const ready = await prepare(file)
  const id = await channel.putImage(ready.data, ready.preview)
  const image = { id, w: ready.w, h: ready.h, ...(ready.animated ? { animated: true as const } : {}) }
  return { image, still: ready.still }
}

const messageOf = (error: unknown) => (error instanceof Error ? error.message : 'Wis could not add that image.')

export function useCanvasImages(
  channel: CanvasChannel,
  openId: MutableRefObject<string | null>,
  docRef: MutableRefObject<CanvasDoc | null>,
  onChange: (doc: CanvasDoc) => void,
  surface: MutableRefObject<SurfaceHandle | null>,
  setNotice: (update: (shown: string | null) => string | null) => void,
): { add: (files: readonly File[], at: { x: number; y: number }) => void; spoken: string } {
  const timer = useRef(0)
  const [spoken, setSpoken] = useState('')
  const queue = useRef<Promise<void>>(Promise.resolve())
  const flash = useCallback(
    (message: string) => {
      window.clearTimeout(timer.current)
      setNotice(() => message)
      timer.current = window.setTimeout(() => setNotice((shown) => (shown === message ? null : shown)), NOTICE_MS)
    },
    [setNotice],
  )

  const add = useCallback(
    (files: readonly File[], at: { x: number; y: number }) => {
      const canvas = openId.current
      const images = files.filter(isImageFile)
      if (images.length === 0) {
        if (files.length > 0) flash(UNSUPPORTED)
        return
      }
      const run = async () => {
        const placed: Placed[] = []
        let notice: string | null = images.length > MAX_IMAGES ? `Added the first ${MAX_IMAGES} images.` : null
        for (const file of images.slice(0, MAX_IMAGES)) {
          try {
            const { image, still } = await storeImage(channel, file)
            placed.push({ image, name: imageName(file.name) })
            if (still && notice === null) notice = STILL
          } catch (error) {
            notice = messageOf(error)
          }
        }
        if (openId.current !== canvas) return
        const doc = docRef.current
        if (placed.length > 0 && doc) {
          const cards = imageCards(placed, at)
          onChange(addCards(doc, cards))
          surface.current?.select(cards.map((c) => c.id))
          setSpoken('')
          requestAnimationFrame(() => setSpoken(addedText(cards.length)))
        }
        if (notice) flash(notice)
      }
      queue.current = queue.current.then(run, run)
    },
    [channel, openId, docRef, onChange, surface, flash],
  )
  return { add, spoken }
}
