/**
 * Copy, cut, paste and duplicate. A clip carries cards, the arrows between
 * them and frames, as a canvas document so reading it back validates it like
 * a load. Other apps get the notes' Markdown.
 */

import {
  CARD_WIDTH,
  MAX_CARD_TEXT,
  MAX_CARDS,
  MAX_EDGES,
  MAX_FRAMES,
  cardsInFrame,
  expandToGroups,
  framesInside,
  parseDoc,
  removeCards,
  serializeDoc,
  type Box,
  type CanvasCard,
  type CanvasDoc,
  type CanvasEdge,
  type CanvasFrame,
} from '@/features/canvas/lib/canvas'
import { deckImageIds } from '@/features/canvas/lib/canvasDeck'
import { GAP, clearShift, type Budget } from '@/features/canvas/lib/canvasLayout'
import { hasRoom, MAX_DOC_BYTES } from '@/features/canvas/lib/canvasTable'

/** Readable only by canvas pages. */
export const CLIP_TYPE = 'application/x-wis-canvas+json'

export interface Clip {
  cards: CanvasCard[]
  edges: CanvasEdge[]
  frames: CanvasFrame[]
}

type HeightOf = (card: CanvasCard) => number
type Point = { x: number; y: number }

const PROBES = 200_000

/** What a frame carries: the cards inside it (whole groups) and its nested frames. */
export function frameContents(
  doc: CanvasDoc,
  frame: CanvasFrame,
  boxes: ReadonlyArray<Box & { id: string }>,
): { cards: Set<string>; frames: Set<string> } {
  return {
    cards: expandToGroups(doc, new Set(cardsInFrame(boxes, frame))),
    frames: new Set([frame.id, ...framesInside(doc.frames, frame)]),
  }
}

export function clipOf(
  doc: CanvasDoc,
  cardIds: ReadonlySet<string>,
  frameIds: ReadonlySet<string> = new Set(),
): Clip | null {
  const cards = doc.cards.filter((c) => cardIds.has(c.id))
  const frames = doc.frames.filter((f) => frameIds.has(f.id))
  if (cards.length === 0 && frames.length === 0) return null
  const taken = new Set(cards.map((c) => c.id))
  const edges = doc.edges.filter((e) => taken.has(e.from) && taken.has(e.to))
  return { cards, edges, frames }
}

/** The notes as Markdown, top to bottom, then left to right. */
export function clipText(clip: Clip): string {
  return clip.cards
    .filter((c) => c.kind === undefined)
    .sort((a, b) => a.y - b.y || a.x - b.x)
    .map((c) => c.text.trim())
    .filter((text) => text !== '')
    .join('\n\n')
}

/** The images the clip's cards show, each once: image cards' and every deck slide's. */
export function clipImages(clip: Clip): string[] {
  return [...new Set(clip.cards.flatMap((c) => (c.image ? [c.image.id] : deckImageIds(c))))]
}

export function writeClip(clip: Clip): string {
  return serializeDoc({ version: 1, view: { x: 0, y: 0, k: 1 }, ...clip })
}

export function readClip(json: string): Clip | null {
  if (json.length > MAX_DOC_BYTES) return null
  const { cards, edges, frames } = parseDoc(json)
  return cards.length === 0 && frames.length === 0 ? null : { cards, edges, frames }
}

/** The clip with new ids throughout; a group of one copied card is dropped. */
export function remint(clip: Clip, mint: () => string = () => crypto.randomUUID()): Clip {
  const cardIds = new Map(clip.cards.map((c) => [c.id, mint()]))
  const frames = clip.frames.map((f) => ({ ...f, id: mint() }))
  const edges = clip.edges.flatMap((e) => {
    const from = cardIds.get(e.from)
    const to = cardIds.get(e.to)
    return from && to ? [{ ...e, id: mint(), from, to }] : []
  })
  const members = new Map<string, number>()
  for (const c of clip.cards) if (c.group) members.set(c.group, (members.get(c.group) ?? 0) + 1)
  const groupIds = new Map([...members].filter(([, n]) => n > 1).map(([g]) => [g, mint()]))
  const cards = clip.cards.map(({ group, ...card }) => {
    const fresh = group === undefined ? undefined : groupIds.get(group)
    return { ...card, id: cardIds.get(card.id) ?? mint(), ...(fresh ? { group: fresh } : {}) }
  })
  return { cards, edges, frames }
}

export function clipBounds(clip: Clip, heightOf: HeightOf): Box {
  const boxes = [
    ...clip.cards.map((c) => ({ x: c.x, y: c.y, w: c.w, h: heightOf(c) })),
    ...clip.frames,
  ]
  const left = Math.min(...boxes.map((b) => b.x))
  const top = Math.min(...boxes.map((b) => b.y))
  const right = Math.max(...boxes.map((b) => b.x + b.w))
  const bottom = Math.max(...boxes.map((b) => b.y + b.h))
  return { x: left, y: top, w: right - left, h: bottom - top }
}

/** The move that centres the clip on a point. */
export function pasteOffset(clip: Clip, at: Point, heightOf: HeightOf): { dx: number; dy: number } {
  const b = clipBounds(clip, heightOf)
  return { dx: Math.round(at.x - (b.x + b.w / 2)), dy: Math.round(at.y - (b.y + b.h / 2)) }
}

/** The move that puts the clip right beside where it is. */
export function besideOffset(clip: Clip, heightOf: HeightOf): { dx: number; dy: number } {
  return { dx: clipBounds(clip, heightOf).w + GAP, dy: 0 }
}

/** The frames a copy at `box` must keep clear of: all but larger ones holding it. */
export function framesOutside(frames: readonly CanvasFrame[], box: Box): CanvasFrame[] {
  const holds = (f: CanvasFrame) =>
    f.w * f.h > box.w * box.h &&
    f.x <= box.x &&
    f.y <= box.y &&
    f.x + f.w >= box.x + box.w &&
    f.y + f.h >= box.y + box.h
  return frames.filter((f) => !holds(f))
}

function moveClip(clip: Clip, dx: number, dy: number): Clip {
  return {
    ...clip,
    cards: clip.cards.map((c) => ({ ...c, x: c.x + dx, y: c.y + dy })),
    frames: clip.frames.map((f) => ({ ...f, x: f.x + dx, y: f.y + dy })),
  }
}

/** The clip moved by (dx, dy), then on to the nearest spot clear of `taken`. */
export function placeClip(
  clip: Clip,
  dx: number,
  dy: number,
  taken: readonly Box[],
  heightOf: HeightOf,
  budget: Budget = { probes: PROBES },
): Clip {
  const moved = moveClip(clip, dx, dy)
  const boxes = [
    ...moved.cards.map((c) => ({ x: c.x, y: c.y, w: c.w, h: heightOf(c) })),
    ...moved.frames,
  ]
  const shift = clearShift(boxes, taken, budget)
  return moveClip(moved, shift.dx, shift.dy)
}

/** The doc with the clip added, or null when it would pass a limit; one holding tables is measured. */
export function withClip(doc: CanvasDoc, clip: Clip): CanvasDoc | null {
  if (
    doc.cards.length + clip.cards.length > MAX_CARDS ||
    doc.edges.length + clip.edges.length > MAX_EDGES ||
    doc.frames.length + clip.frames.length > MAX_FRAMES
  ) {
    return null
  }
  const cards = doc.fitAll ? clip.cards.map((c) => ({ ...c, fit: true as const })) : clip.cards
  const next = {
    ...doc,
    cards: [...doc.cards, ...cards],
    edges: [...doc.edges, ...clip.edges],
    frames: [...doc.frames, ...clip.frames],
  }
  return clip.cards.some((c) => c.table) && !hasRoom(next) ? null : next
}

/** Copies laid exactly over the items, for an Alt-drag to carry off; null past a limit. */
export function copyInPlace(
  doc: CanvasDoc,
  cardIds: ReadonlySet<string>,
  frameIds: ReadonlySet<string>,
  mint?: () => string,
): { doc: CanvasDoc; clip: Clip } | null {
  const taken = clipOf(doc, cardIds, frameIds)
  if (!taken) return null
  const clip = remint(taken, mint)
  const next = withClip(doc, clip)
  return next && { doc: next, clip }
}

/** The doc with a cut clip taken out. */
export function withoutClip(doc: CanvasDoc, clip: Clip): CanvasDoc {
  const frames = new Set(clip.frames.map((f) => f.id))
  const rest = removeCards(doc, new Set(clip.cards.map((c) => c.id)))
  return { ...rest, frames: rest.frames.filter((f) => !frames.has(f.id)) }
}

/** A note holding text pasted from another app. */
export function noteFromText(
  text: string,
  at: Point,
  mint: () => string = () => crypto.randomUUID(),
): CanvasCard | null {
  const tidy = text.replace(/\r\n?/g, '\n').trim()
  if (tidy === '') return null
  // Never end on half of a surrogate pair.
  const split = /[\uD800-\uDBFF]/.test(tidy.charAt(MAX_CARD_TEXT - 1))
  const kept = tidy.slice(0, split ? MAX_CARD_TEXT - 1 : MAX_CARD_TEXT)
  return { id: mint(), x: at.x - CARD_WIDTH / 2, y: at.y, w: CARD_WIDTH, text: kept }
}
