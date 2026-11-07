/** An image card's record: the stored image it shows and its size in pixels. */
export interface CardImage {
  id: string
  w: number
  h: number
  /** A moving GIF; its preview is a still, for the collapsed square only. */
  animated?: true
}

export const MAX_IMAGE_NAME = 120
const MAX_PIXELS = 100_000
const IMAGE_ID = /^[0-9a-f]{32}$/

const finite = (n: unknown): n is number => typeof n === 'number' && Number.isFinite(n)

export function readImage(raw: unknown): CardImage | null {
  if (typeof raw !== 'object' || raw === null) return null
  const { id, w, h, animated } = raw as Record<string, unknown>
  if (typeof id !== 'string' || !IMAGE_ID.test(id)) return null
  if (!finite(w) || !finite(h) || w < 1 || h < 1) return null
  const image: CardImage = { id, w: Math.min(w, MAX_PIXELS), h: Math.min(h, MAX_PIXELS) }
  return animated === true ? { ...image, animated } : image
}
