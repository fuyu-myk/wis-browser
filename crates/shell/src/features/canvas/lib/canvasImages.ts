/**
 * Image cards. Rust keeps each image apart from the document, which names it
 * by id; images over `PREVIEW_SIDE` also keep a smaller preview, shown until a
 * card is drawn larger than the preview's pixels.
 */

import {
  MAX_CARD_HEIGHT,
  MAX_CARD_WIDTH,
  MAX_IMAGE_NAME,
  MIN_CARD_WIDTH,
  MIN_SHAPE_HEIGHT,
  type CanvasCard,
  type CanvasDoc,
  type CardImage,
} from '@/features/canvas/lib/canvas'

/** The longest side an image is stored at. */
export const MAX_IMAGE_SIDE = 2560
export const PREVIEW_SIDE = 1024
export const MAX_IMAGE_BYTES = 16 * 1024 * 1024
export const MAX_PREVIEW_BYTES = 4 * 1024 * 1024
/** How many images one paste or drop adds. */
export const MAX_IMAGES = 20
/** The box a new image card shows its image within. */
export const IMAGE_BOX = 480
export const IMAGE_GAP = 24

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n))

export const isImageFile = (file: { type: string }): boolean =>
  file.type.startsWith('image/') && file.type !== 'image/svg+xml'

/** The size an image scales to so its longer side fits `max`; never larger. */
export function scaled(w: number, h: number, max: number): { w: number; h: number } {
  const k = Math.min(1, max / Math.max(w, h))
  return { w: Math.max(1, Math.round(w * k)), h: Math.max(1, Math.round(h * k)) }
}

const heightFor = (image: CardImage, w: number) =>
  clamp(Math.round((w * image.h) / image.w), MIN_SHAPE_HEIGHT, MAX_CARD_HEIGHT)

/** How a new card first shows an image: within `IMAGE_BOX`, never narrower than a card can be. */
export function cardSize(image: { w: number; h: number }): { w: number; h: number } {
  const k = Math.min(1, IMAGE_BOX / Math.max(image.w, image.h))
  const w = clamp(Math.round(image.w * k), MIN_CARD_WIDTH, MAX_CARD_WIDTH)
  return { w, h: heightFor({ id: '', ...image }, w) }
}

export function imageName(file: string): string {
  const name = file.trim().replace(/\.[a-z0-9]+$/i, '').replace(/\s+/g, ' ').trim()
  return name === '' ? 'Image' : Array.from(name).slice(0, MAX_IMAGE_NAME).join('')
}

export interface Placed {
  image: CardImage
  name: string
}

/** Cards for stored images, side by side and centred on a point. */
export function imageCards(
  placed: readonly Placed[],
  at: { x: number; y: number },
  newId: () => string = () => crypto.randomUUID(),
): CanvasCard[] {
  const sizes = placed.map((p) => cardSize(p.image))
  const span = sizes.reduce((sum, s) => sum + s.w, 0) + IMAGE_GAP * (sizes.length - 1)
  let x = at.x - span / 2
  return placed.map(({ image, name }, i) => {
    const { w, h } = sizes[i]
    const card: CanvasCard = { id: newId(), x, y: at.y - h / 2, w, h, kind: 'image', image, text: name }
    x += w + IMAGE_GAP
    return card
  })
}

export function addCards(doc: CanvasDoc, cards: readonly CanvasCard[]): CanvasDoc {
  return cards.length === 0 ? doc : { ...doc, cards: [...doc.cards, ...cards] }
}

/** Whether a card is drawn with more pixels than its image's preview holds. */
export function needsFull(card: CanvasCard, zoom: number, pixelRatio: number): boolean {
  const image = card.image
  if (!image || Math.max(image.w, image.h) <= PREVIEW_SIDE) return false
  return Math.max(card.w, card.h ?? 0) * zoom * pixelRatio > PREVIEW_SIDE
}

export const imageSrc = (id: string, full: boolean): string => `/image/${id}${full ? '' : '/small'}`

/** Image cards keep their image's proportions: a width sets the height, a height the width. */
export function keepRatio(card: CanvasCard, field: 'w' | 'h', value: number): { w: number; h: number } {
  const image = card.image
  if (!image) return { w: card.w, h: card.h ?? 0 }
  if (field === 'w') {
    const w = clamp(Math.round(value), MIN_CARD_WIDTH, MAX_CARD_WIDTH)
    return { w, h: heightFor(image, w) }
  }
  const h = clamp(Math.round(value), MIN_SHAPE_HEIGHT, MAX_CARD_HEIGHT)
  return { w: clamp(Math.round((h * image.w) / image.h), MIN_CARD_WIDTH, MAX_CARD_WIDTH), h }
}

/** Fitting an image card gives it back its image's proportions at its width. */
export function fitImages(doc: CanvasDoc, ids: readonly string[]): CanvasDoc {
  const picked = new Set(ids)
  const takes = (c: CanvasCard) => picked.has(c.id) && !c.collapsed && !!c.image && keepRatio(c, 'w', c.w).h !== c.h
  if (!doc.cards.some(takes)) return doc
  return { ...doc, cards: doc.cards.map((c) => (takes(c) ? { ...c, ...keepRatio(c, 'w', c.w) } : c)) }
}
