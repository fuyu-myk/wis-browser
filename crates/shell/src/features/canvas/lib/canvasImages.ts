/**
 * Image cards. Rust keeps each image apart from the document, which names it
 * by id; images over `PREVIEW_SIDE` also keep a smaller preview, shown until a
 * card is drawn larger than the preview's pixels.
 */

import {
  CAPTION_HEIGHT,
  MAX_CARD_HEIGHT,
  MAX_CARD_WIDTH,
  MAX_IMAGE_NAME,
  MIN_CARD_WIDTH,
  MIN_SHAPE_HEIGHT,
  type CanvasCard,
  type CanvasDoc,
  type CardImage,
} from '@/features/canvas/lib/canvas'
import { deckHeight, MIN_DECK_HEIGHT, shownSlide, slidesNeedFull } from '@/features/canvas/lib/canvasDeck'
import { tableFit } from '@/features/canvas/lib/canvasTable'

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

export interface SizeLimits {
  minW: number
  maxW: number
  minH: number
  maxH: number
}

const IMAGE_LIMITS: SizeLimits = { minW: MIN_CARD_WIDTH, maxW: MAX_CARD_WIDTH, minH: MIN_SHAPE_HEIGHT, maxH: MAX_CARD_HEIGHT }


/** The limits of a picture with a caption `extra` high below it. */
const pictureLimits = (extra: number): SizeLimits =>
  extra === 0 ? IMAGE_LIMITS : { ...IMAGE_LIMITS, minH: Math.max(1, IMAGE_LIMITS.minH - extra), maxH: IMAGE_LIMITS.maxH - extra }

/** The size that keeps `ratio` (width over height) within the limits; when no size can, each side is clamped. */
export function withRatio(w: number, ratio: number, limits: SizeLimits): { w: number; h: number } {
  const lo = Math.max(limits.minW, limits.minH * ratio)
  const hi = Math.min(limits.maxW, limits.maxH * ratio)
  if (lo > hi) {
    const width = clamp(w, limits.minW, limits.maxW)
    return { w: width, h: clamp(width / ratio, limits.minH, limits.maxH) }
  }
  const width = clamp(w, lo, hi)
  return { w: width, h: width / ratio }
}

const rounded = ({ w, h }: { w: number; h: number }) => ({ w: Math.round(w), h: Math.round(h) })

/** How a new card first shows an image: within `IMAGE_BOX`, never narrower than a card can be, with room for a caption below. */
export function cardSize(image: { w: number; h: number }, captioned = false): { w: number; h: number } {
  const extra = captioned ? CAPTION_HEIGHT : 0
  const k = Math.min(1, IMAGE_BOX / Math.max(image.w, image.h))
  const size = rounded(withRatio(image.w * k, image.w / image.h, pictureLimits(extra)))
  return { w: size.w, h: size.h + extra }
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

/** Images placed before their preview was stored. */
export const previewDue = new Set<string>()

/** Whether a card is drawn with more pixels than its image's preview holds. */
export function needsFull(card: CanvasCard, zoom: number, pixelRatio: number): boolean {
  if (card.deck) return slidesNeedFull(card, zoom, pixelRatio)
  const image = card.image
  if (!image || Math.max(image.w, image.h) <= PREVIEW_SIDE) return false
  if (image.animated || previewDue.has(image.id)) return true
  return Math.max(card.w, card.h ?? 0) * zoom * pixelRatio > PREVIEW_SIDE
}

/** Where an image loads from: itself, or its preview. */
export const imageSrc = (image: { id: string; w: number; h: number }, full: boolean): string =>
  `/image/${image.id}${full || Math.max(image.w, image.h) <= PREVIEW_SIDE ? '' : '/small'}`

/** Image cards keep their image's proportions: a width sets the height, a height the width; a caption keeps its line. */
export function keepRatio(card: CanvasCard, field: 'w' | 'h', value: number): { w: number; h: number } {
  const image = card.image
  if (!image) return { w: card.w, h: card.h ?? 0 }
  const extra = card.caption ? CAPTION_HEIGHT : 0
  const ratio = image.w / image.h
  const size = rounded(withRatio(field === 'w' ? value : (value - extra) * ratio, ratio, pictureLimits(extra)))
  return { w: size.w, h: size.h + extra }
}

/** The height that fits a deck card to its shown slide at its width. */
function deckFit(card: CanvasCard): number | undefined {
  const deck = card.deck
  return deck && clamp(deckHeight(card.w, deck.slides[shownSlide(deck)].image), MIN_DECK_HEIGHT, MAX_CARD_HEIGHT)
}

/** Fitting an image card gives it back its image's proportions at its width; a table fits its sheet. */
export function fitImages(doc: CanvasDoc, ids: readonly string[]): CanvasDoc {
  const picked = new Set(ids)
  const fitted = (c: CanvasCard) => (c.deck ? { w: c.w, h: deckFit(c) } : c.table ? tableFit(c) : keepRatio(c, 'w', c.w))
  const takes = (c: CanvasCard) => {
    if (!picked.has(c.id) || c.collapsed || !(c.image || c.deck || c.table)) return false
    const size = fitted(c)
    return size.w !== c.w || size.h !== c.h
  }
  if (!doc.cards.some(takes)) return doc
  return { ...doc, cards: doc.cards.map((c) => (takes(c) ? { ...c, ...fitted(c) } : c)) }
}

export const addedText = (count: number): string => (count === 1 ? 'Added an image.' : `Added ${count} images.`)
