/** Rust stores the document opaquely, so reading one back trusts nothing. */

import { MIN_DECK_HEIGHT, readDeck, type CardDeck } from '@/features/canvas/lib/cardDeck'
import { MAX_IMAGE_NAME, readImage, type CardImage } from '@/features/canvas/lib/cardImage'
import { isNoteShape, SHAPE_SIZE, type NoteShape } from '@/features/canvas/lib/canvasShapes'
import { fuzzyMatch } from '@/lib/palette'

export { MAX_IMAGE_NAME, SHAPE_SIZE }
export type { CardDeck, CardImage }

export interface CanvasView {
  x: number
  y: number
  k: number
}

/** Tints for cards and frames, painted per theme; `accent` follows the browser's. */
export const CARD_COLORS = ['accent', 'red', 'orange', 'yellow', 'green', 'blue', 'purple'] as const
export type CardColor = (typeof CARD_COLORS)[number]

export const isCardColor = (value: unknown): value is CardColor =>
  typeof value === 'string' && (CARD_COLORS as readonly string[]).includes(value)

export type CardTint = CardColor | 'none'

export const isCardTint = (value: unknown): value is CardTint => value === 'none' || isCardColor(value)

export function withColor<T extends { color?: CardColor }>(item: T, tint: CardTint): T {
  if (tint !== 'none') return { ...item, color: tint }
  const plain = { ...item }
  delete plain.color
  return plain
}

export interface CanvasCard {
  id: string
  x: number
  y: number
  w: number
  text: string
  group?: string
  kind?: 'html' | 'image' | 'deck'
  image?: CardImage
  deck?: CardDeck
  h?: number
  color?: CardColor
  fit?: true
  shape?: NoteShape
  collapsed?: { w: number; h?: number }
  caption?: true
}

export interface CanvasFrame {
  id: string
  x: number
  y: number
  w: number
  h: number
  title: string
  color?: CardColor
}

/** How an arrow looks; left out, it is a curve with one head at its end. */
export interface EdgeLook {
  shape?: 'straight'
  heads?: 'none' | 'both'
}

export interface CanvasEdge extends EdgeLook {
  id: string
  from: string
  to: string
  label?: string
}

export type EdgeShape = 'curved' | 'straight'
export type EdgeHeads = 'none' | 'end' | 'both'

export const MAX_LABEL_CHARS = 60

export function tidyLabel(raw: string): string {
  return Array.from(raw.split(/\s+/).filter(Boolean).join(' ')).slice(0, MAX_LABEL_CHARS).join('')
}

export interface CanvasDoc {
  version: 1
  view: CanvasView
  cards: CanvasCard[]
  edges: CanvasEdge[]
  frames: CanvasFrame[]
  fitAll?: true
}

export interface CanvasSummary {
  id: string
  name: string
  updatedAt: number
}

export const MIN_ZOOM = 0.1
export const MAX_ZOOM = 4
export const CARD_WIDTH = 280
export const MIN_CARD_WIDTH = 120
export const MAX_CARD_WIDTH = 1200
export const MIN_CARD_HEIGHT = 80
export const MAX_CARD_HEIGHT = 4000
export const HTML_CARD_WIDTH = 480
export const HTML_CARD_HEIGHT = 320
export const MIN_SHAPE_HEIGHT = 40
export const CAPTION_HEIGHT = 28
export const COLLAPSED_SIZE = 56
export const SMALL_SQUARE = 120
export const MAX_CARD_TEXT = 20_000
export const MAX_HTML_TEXT = 500_000
const STARTER_HTML = `<!doctype html>
<style>
  body { margin: 0; height: 100vh; display: grid; place-items: center; font: 15px system-ui }
  button { font: inherit; padding: 8px 16px }
</style>
<button>Clicked 0 times</button>
<script>
  let clicks = 0
  const button = document.querySelector('button')
  button.onclick = () => (button.textContent = \`Clicked \${++clicks} times\`)
</script>
`
export const MAX_CARDS = 5000
export const MAX_EDGES = 10_000
export const MAX_FRAMES = 1000
export const MAX_FRAME_SIZE = 20_000
export const MIN_FRAME_W = 160
export const MIN_FRAME_H = 120
export const FRAME_PAD = 32
export const MAX_COORD = 10_000_000
const MAX_ID = 64

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n))
const finite = (n: unknown): n is number => typeof n === 'number' && Number.isFinite(n)
const isRecord = (v: unknown): v is Record<string, unknown> =>
  typeof v === 'object' && v !== null && !Array.isArray(v)

export function emptyDoc(): CanvasDoc {
  return { version: 1, view: { x: 0, y: 0, k: 1 }, cards: [], edges: [], frames: [] }
}

function readView(raw: unknown): CanvasView {
  if (!isRecord(raw) || !finite(raw.x) || !finite(raw.y) || !finite(raw.k)) return emptyDoc().view
  return {
    x: clamp(raw.x, -MAX_COORD, MAX_COORD),
    y: clamp(raw.y, -MAX_COORD, MAX_COORD),
    k: clamp(raw.k, MIN_ZOOM, MAX_ZOOM),
  }
}

function readCard(raw: unknown): CanvasCard | null {
  if (!isRecord(raw)) return null
  const { id, x, y, w, h, text, group, kind, color, fit, shape, collapsed, caption } = raw
  if (typeof id !== 'string' || id === '' || id.length > MAX_ID) return null
  if (!finite(x) || !finite(y) || typeof text !== 'string') return null
  const html = kind === 'html'
  const image = kind === 'image' ? readImage(raw.image) : undefined
  const deck = kind === 'deck' ? readDeck(raw.deck) : undefined
  if (image === null || deck === null) return null
  const card: CanvasCard = {
    id,
    x: clamp(x, -MAX_COORD, MAX_COORD),
    y: clamp(y, -MAX_COORD, MAX_COORD),
    w: clamp(finite(w) ? w : CARD_WIDTH, MIN_CARD_WIDTH, MAX_CARD_WIDTH),
    text: text.slice(0, html ? MAX_HTML_TEXT : image || deck ? MAX_IMAGE_NAME : MAX_CARD_TEXT),
  }
  if (typeof group === 'string' && group !== '' && group.length <= MAX_ID) card.group = group
  if (isCardColor(color)) card.color = color
  if (fit === true && !image && !deck) card.fit = true
  if (image) {
    card.kind = 'image'
    card.image = image
    if (caption === true) card.caption = true
    const extra = card.caption ? CAPTION_HEIGHT : 0
    card.h = clamp(finite(h) ? h : (card.w * image.h) / image.w + extra, MIN_SHAPE_HEIGHT, MAX_CARD_HEIGHT)
  }
  if (deck) {
    card.kind = 'deck'
    card.deck = deck
    card.h = clamp(finite(h) ? h : MIN_DECK_HEIGHT, MIN_DECK_HEIGHT, MAX_CARD_HEIGHT)
  }
  if (!html && !image && !deck && isNoteShape(shape)) {
    card.shape = shape
    card.h = clamp(finite(h) ? h : SHAPE_SIZE[shape].h, MIN_SHAPE_HEIGHT, MAX_CARD_HEIGHT)
  }
  if (html) {
    card.kind = 'html'
    card.h = clamp(finite(h) ? h : HTML_CARD_HEIGHT, MIN_CARD_HEIGHT, MAX_CARD_HEIGHT)
  }
  if (isRecord(collapsed) && finite(collapsed.w)) {
    const remembered = clamp(collapsed.w, MIN_CARD_WIDTH, MAX_CARD_WIDTH)
    const tall = hasHeight(card) && finite(collapsed.h) ? clamp(collapsed.h, minHeightOf(card), MAX_CARD_HEIGHT) : undefined
    card.collapsed = tall === undefined ? { w: remembered } : { w: remembered, h: tall }
    card.w = COLLAPSED_SIZE
    card.h = COLLAPSED_SIZE
  }
  return card
}

export function parseDoc(text: string): CanvasDoc {
  let raw: unknown
  try {
    raw = JSON.parse(text)
  } catch {
    return emptyDoc()
  }
  if (!isRecord(raw) || raw.version !== 1) return emptyDoc()
  const seen = new Set<string>()
  const cards: CanvasCard[] = []
  for (const entry of Array.isArray(raw.cards) ? raw.cards : []) {
    const card = readCard(entry)
    if (card === null || seen.has(card.id)) continue
    seen.add(card.id)
    cards.push(card)
    if (cards.length === MAX_CARDS) break
  }
  return {
    version: 1,
    view: readView(raw.view),
    cards,
    edges: readEdges(raw.edges, seen),
    frames: readFrames(raw.frames),
    ...(raw.fitAll === true ? { fitAll: true } : {}),
  }
}

function readFrames(raw: unknown): CanvasFrame[] {
  const frames: CanvasFrame[] = []
  const ids = new Set<string>()
  for (const entry of Array.isArray(raw) ? raw : []) {
    if (!isRecord(entry)) continue
    const { id, x, y, w, h, title, color } = entry
    if (typeof id !== 'string' || id === '' || id.length > MAX_ID || ids.has(id)) continue
    if (!finite(x) || !finite(y) || !finite(w) || !finite(h) || typeof title !== 'string') continue
    ids.add(id)
    frames.push({
      id,
      x: clamp(x, -MAX_COORD, MAX_COORD),
      y: clamp(y, -MAX_COORD, MAX_COORD),
      w: clamp(w, MIN_FRAME_W, MAX_FRAME_SIZE),
      h: clamp(h, MIN_FRAME_H, MAX_FRAME_SIZE),
      title: tidyName(title),
      ...(isCardColor(color) ? { color } : {}),
    })
    if (frames.length === MAX_FRAMES) break
  }
  return frames
}

function readEdges(raw: unknown, cardIds: ReadonlySet<string>): CanvasEdge[] {
  const edges: CanvasEdge[] = []
  const pairs = new Set<string>()
  for (const entry of Array.isArray(raw) ? raw : []) {
    if (!isRecord(entry)) continue
    const { id, from, to, shape, heads, label } = entry
    if (typeof id !== 'string' || id === '' || id.length > MAX_ID) continue
    if (typeof from !== 'string' || typeof to !== 'string' || from === to) continue
    if (!cardIds.has(from) || !cardIds.has(to) || pairs.has(`${from}>${to}`)) continue
    pairs.add(`${from}>${to}`)
    const tidy = typeof label === 'string' ? tidyLabel(label) : ''
    edges.push({
      id,
      from,
      to,
      ...(shape === 'straight' ? { shape } : {}),
      ...(heads === 'none' || heads === 'both' ? { heads } : {}),
      ...(tidy !== '' ? { label: tidy } : {}),
    })
    if (edges.length === MAX_EDGES) break
  }
  return edges
}

export function serializeDoc(doc: CanvasDoc): string {
  return JSON.stringify(doc)
}

export function addCard(doc: CanvasDoc, card: CanvasCard): CanvasDoc {
  return { ...doc, cards: [...doc.cards, doc.fitAll ? { ...card, fit: true } : card] }
}

export function updateCard(
  doc: CanvasDoc,
  id: string,
  patch: Partial<Omit<CanvasCard, 'id'>>,
): CanvasDoc {
  if (!doc.cards.some((c) => c.id === id)) return doc
  return { ...doc, cards: doc.cards.map((c) => (c.id === id ? { ...c, ...patch } : c)) }
}

export function removeCard(doc: CanvasDoc, id: string): CanvasDoc {
  return removeCards(doc, new Set([id]))
}

export function moveCards(
  doc: CanvasDoc,
  ids: ReadonlySet<string>,
  dx: number,
  dy: number,
): CanvasDoc {
  if (dx === 0 && dy === 0) return doc
  return {
    ...doc,
    cards: doc.cards.map((c) => (ids.has(c.id) ? { ...c, x: c.x + dx, y: c.y + dy } : c)),
  }
}

export function removeCards(doc: CanvasDoc, ids: ReadonlySet<string>): CanvasDoc {
  if (!doc.cards.some((c) => ids.has(c.id))) return doc
  return {
    ...doc,
    cards: doc.cards.filter((c) => !ids.has(c.id)),
    edges: doc.edges.filter((e) => !ids.has(e.from) && !ids.has(e.to)),
  }
}

export function groupCards(
  doc: CanvasDoc,
  ids: ReadonlySet<string>,
  group: string = crypto.randomUUID(),
): CanvasDoc {
  if (doc.cards.filter((c) => ids.has(c.id)).length < 2) return doc
  return { ...doc, cards: doc.cards.map((c) => (ids.has(c.id) ? { ...c, group } : c)) }
}

export function ungroupCards(doc: CanvasDoc, ids: ReadonlySet<string>): CanvasDoc {
  const groups = new Set(doc.cards.filter((c) => ids.has(c.id) && c.group).map((c) => c.group))
  if (groups.size === 0) return doc
  return {
    ...doc,
    cards: doc.cards.map((c) => {
      if (!c.group || !groups.has(c.group)) return c
      const free = { ...c }
      delete free.group
      return free
    }),
  }
}

export function canGroup(doc: CanvasDoc, ids: ReadonlySet<string>): boolean {
  const picked = doc.cards.filter((c) => ids.has(c.id))
  const group = picked[0]?.group
  if (picked.length < 2) return false
  if (!group || picked.some((c) => c.group !== group)) return true
  return doc.cards.filter((c) => c.group === group).length !== picked.length
}

export function canUngroup(doc: CanvasDoc, ids: ReadonlySet<string>): boolean {
  return groupsIn(doc, ids).size > 0
}

export function groupsIn(doc: CanvasDoc, ids: ReadonlySet<string>): Map<string, string[]> {
  const groups = new Map<string, string[]>()
  for (const c of doc.cards) {
    if (!c.group) continue
    const cards = groups.get(c.group)
    if (cards) cards.push(c.id)
    else groups.set(c.group, [c.id])
  }
  return new Map([...groups].filter(([, cards]) => cards.length > 1 && cards.some((id) => ids.has(id))))
}

export function expandToGroups(doc: CanvasDoc, ids: ReadonlySet<string>): Set<string> {
  const groups = new Set(doc.cards.filter((c) => ids.has(c.id) && c.group).map((c) => c.group))
  return new Set(doc.cards.filter((c) => ids.has(c.id) || (c.group && groups.has(c.group))).map((c) => c.id))
}

export function frameAround(boxes: readonly Box[], pad: number = FRAME_PAD): Box {
  const left = Math.min(...boxes.map((b) => b.x))
  const top = Math.min(...boxes.map((b) => b.y))
  const right = Math.max(...boxes.map((b) => b.x + b.w))
  const bottom = Math.max(...boxes.map((b) => b.y + b.h))
  return { x: left - pad, y: top - pad, w: right - left + 2 * pad, h: bottom - top + 2 * pad }
}

export function framesInside(frames: readonly CanvasFrame[], outer: CanvasFrame): string[] {
  return frames
    .filter(
      (f) =>
        f.id !== outer.id &&
        f.x >= outer.x &&
        f.y >= outer.y &&
        f.x + f.w <= outer.x + outer.w &&
        f.y + f.h <= outer.y + outer.h,
    )
    .map((f) => f.id)
}

export function cardsInFrame(boxes: ReadonlyArray<Box & { id: string }>, frame: Box): string[] {
  return boxes
    .filter((b) => {
      const cx = b.x + b.w / 2
      const cy = b.y + b.h / 2
      return cx >= frame.x && cx <= frame.x + frame.w && cy >= frame.y && cy <= frame.y + frame.h
    })
    .map((b) => b.id)
}

export function newFrame(box: Box, id: string = crypto.randomUUID()): CanvasFrame {
  return {
    id,
    x: box.x,
    y: box.y,
    w: Math.max(MIN_FRAME_W, box.w),
    h: Math.max(MIN_FRAME_H, box.h),
    title: 'Frame',
  }
}

export function addFrame(doc: CanvasDoc, frame: CanvasFrame): CanvasDoc {
  return { ...doc, frames: [...doc.frames, frame] }
}

export function moveFrames(
  doc: CanvasDoc,
  frames: ReadonlySet<string>,
  cards: ReadonlySet<string>,
  dx: number,
  dy: number,
): CanvasDoc {
  if (dx === 0 && dy === 0) return doc
  const moved = moveCards(doc, cards, dx, dy)
  return { ...moved, frames: doc.frames.map((f) => (frames.has(f.id) ? { ...f, x: f.x + dx, y: f.y + dy } : f)) }
}

export function resizeFrame(doc: CanvasDoc, id: string, w: number, h: number): CanvasDoc {
  const width = clamp(w, MIN_FRAME_W, MAX_FRAME_SIZE)
  const height = clamp(h, MIN_FRAME_H, MAX_FRAME_SIZE)
  const frame = doc.frames.find((f) => f.id === id)
  if (!frame || (frame.w === width && frame.h === height)) return doc
  return { ...doc, frames: doc.frames.map((f) => (f.id === id ? { ...f, w: width, h: height } : f)) }
}

export function renameFrame(doc: CanvasDoc, id: string, title: string): CanvasDoc {
  const tidy = tidyName(title)
  if (tidy === '' || !doc.frames.some((f) => f.id === id && f.title !== tidy)) return doc
  return { ...doc, frames: doc.frames.map((f) => (f.id === id ? { ...f, title: tidy } : f)) }
}

export function removeFrame(doc: CanvasDoc, id: string): CanvasDoc {
  if (!doc.frames.some((f) => f.id === id)) return doc
  return { ...doc, frames: doc.frames.filter((f) => f.id !== id) }
}

export function addEdge(
  doc: CanvasDoc,
  from: string,
  to: string,
  id: string = crypto.randomUUID(),
): CanvasDoc {
  const known = (cardId: string) => doc.cards.some((c) => c.id === cardId)
  const exists = doc.edges.some((e) => e.from === from && e.to === to)
  if (from === to || exists || !known(from) || !known(to)) return doc
  return { ...doc, edges: [...doc.edges, { id, from, to }] }
}

/** An arrow with a new line, heads or label; the defaults (curved, one head,
 *  no label) are stored as nothing. */
export function styleEdge(
  doc: CanvasDoc,
  id: string,
  change: { shape?: string; heads?: string; label?: string },
): CanvasDoc {
  const edge = doc.edges.find((e) => e.id === id)
  if (!edge) return doc
  const shape = change.shape === 'curved' || change.shape === 'straight' ? change.shape : (edge.shape ?? 'curved')
  const heads =
    change.heads === 'none' || change.heads === 'end' || change.heads === 'both' ? change.heads : (edge.heads ?? 'end')
  const label = change.label === undefined ? (edge.label ?? '') : tidyLabel(change.label)
  const next: CanvasEdge = {
    id: edge.id,
    from: edge.from,
    to: edge.to,
    ...(shape === 'straight' ? { shape } : {}),
    ...(heads !== 'end' ? { heads } : {}),
    ...(label !== '' ? { label } : {}),
  }
  const same = next.shape === edge.shape && next.heads === edge.heads && next.label === edge.label
  return same ? doc : { ...doc, edges: doc.edges.map((e) => (e.id === id ? next : e)) }
}

export function removeEdge(doc: CanvasDoc, id: string): CanvasDoc {
  if (!doc.edges.some((e) => e.id === id)) return doc
  return { ...doc, edges: doc.edges.filter((e) => e.id !== id) }
}

export const ARROW_LENGTH = 12

interface Point {
  x: number
  y: number
}

interface Ends {
  start: boolean
  end: boolean
}

interface Drawn {
  d: string
  mid: Point
}

/**
 * A curve leaving `start` along `out` and arriving at `tip` from roughly
 * `into`, leaning toward `start` so the head turns with it. Each end with a
 * head stops one head-length short, aimed so the head's tip lands on the
 * point.
 */
function curve(start: Point, out: Point, tip: Point, into: Point, reach: number, heads: Ends): Drawn {
  const apart = Math.hypot(tip.x - start.x, tip.y - start.y)
  const room = heads.start ? apart / 2 : apart
  const lead = heads.start ? Math.min(ARROW_LENGTH, room) : 0
  const from = { x: start.x + out.x * lead, y: start.y + out.y * lead }
  const c1 = { x: start.x + out.x * reach, y: start.y + out.y * reach }
  const c2 = {
    x: tip.x + into.x * reach * 0.6 + (start.x - tip.x) * 0.2,
    y: tip.y + into.y * reach * 0.6 + (start.y - tip.y) * 0.2,
  }
  let ux = tip.x - c2.x
  let uy = tip.y - c2.y
  if (ux === 0 && uy === 0) {
    ux = tip.x - start.x
    uy = tip.y - start.y
  }
  const length = Math.hypot(ux, uy) || 1
  const back = heads.end ? Math.min(ARROW_LENGTH, room) / length : 0
  const p2 = { x: c2.x - ux * back, y: c2.y - uy * back }
  const p3 = { x: tip.x - ux * back, y: tip.y - uy * back }
  return {
    d: `M${from.x},${from.y} C${c1.x},${c1.y} ${p2.x},${p2.y} ${p3.x},${p3.y}`,
    mid: { x: (from.x + 3 * c1.x + 3 * p2.x + p3.x) / 8, y: (from.y + 3 * c1.y + 3 * p2.y + p3.y) / 8 },
  }
}

function line(start: Point, tip: Point, heads: Ends): Drawn {
  const apart = Math.hypot(tip.x - start.x, tip.y - start.y)
  const ux = apart === 0 ? 0 : (tip.x - start.x) / apart
  const uy = apart === 0 ? 0 : (tip.y - start.y) / apart
  const room = heads.start ? apart / 2 : apart
  const lead = heads.start ? Math.min(ARROW_LENGTH, room) : 0
  const back = heads.end ? Math.min(ARROW_LENGTH, room) : 0
  return {
    d: `M${start.x + ux * lead},${start.y + uy * lead} L${tip.x - ux * back},${tip.y - uy * back}`,
    mid: { x: (start.x + tip.x) / 2, y: (start.y + tip.y) / 2 },
  }
}

/** Between the middles of the sides of `a` and `b` that face each other,
 *  with the point a label sits on. */
export function edgeGeometry(
  a: Box,
  b: Box,
  look: EdgeLook = {},
): { x1: number; y1: number; x2: number; y2: number; d: string; mid: Point } {
  const dx = b.x + b.w / 2 - (a.x + a.w / 2)
  const dy = b.y + b.h / 2 - (a.y + a.h / 2)
  const across = Math.abs(dx) >= Math.abs(dy)
  const s = (across ? dx : dy) < 0 ? -1 : 1
  const lean = (box: Box) => (box.slant ?? 0) / 2
  const start = across
    ? { x: s > 0 ? a.x + a.w - lean(a) : a.x + lean(a), y: a.y + a.h / 2 }
    : { x: a.x + a.w / 2, y: s > 0 ? a.y + a.h : a.y }
  const tip = across
    ? { x: s > 0 ? b.x + lean(b) : b.x + b.w - lean(b), y: b.y + b.h / 2 }
    : { x: b.x + b.w / 2, y: s > 0 ? b.y : b.y + b.h }
  const out = across ? { x: s, y: 0 } : { x: 0, y: s }
  const into = { x: -out.x, y: -out.y }
  const reach = Math.max(40, Math.abs(across ? tip.x - start.x : tip.y - start.y) / 2)
  const heads = { start: look.heads === 'both', end: look.heads !== 'none' }
  const drawn = look.shape === 'straight' ? line(start, tip, heads) : curve(start, out, tip, into, reach, heads)
  return { x1: start.x, y1: start.y, x2: tip.x, y2: tip.y, ...drawn }
}

/** The link being drawn from a side's middle to the pointer. */
export function pointerArrow(start: Point, out: Point, tip: Point): string {
  const dist = Math.hypot(tip.x - start.x, tip.y - start.y)
  const into = dist === 0 ? { x: 0, y: 0 } : { x: (start.x - tip.x) / dist, y: (start.y - tip.y) / dist }
  return curve(start, out, tip, into, Math.max(40, dist / 2), { start: false, end: true }).d
}

export interface Box {
  x: number
  y: number
  w: number
  h: number
  /** How far a parallelogram's sides lean; arrows meet them halfway in. */
  slant?: number
}

export function boxBetween(ax: number, ay: number, bx: number, by: number): Box {
  return { x: Math.min(ax, bx), y: Math.min(ay, by), w: Math.abs(bx - ax), h: Math.abs(by - ay) }
}

export function cardsTouching(boxes: ReadonlyArray<Box & { id: string }>, box: Box): string[] {
  return boxes
    .filter((b) => b.x <= box.x + box.w && b.x + b.w >= box.x && b.y <= box.y + box.h && b.y + b.h >= box.y)
    .map((b) => b.id)
}

export const HISTORY_LIMIT = 100

export interface History {
  past: CanvasDoc[]
  future: CanvasDoc[]
}

export function emptyHistory(): History {
  return { past: [], future: [] }
}

export function record(history: History, before: CanvasDoc): History {
  return { past: [...history.past, before].slice(-HISTORY_LIMIT), future: [] }
}

export function undo(history: History, current: CanvasDoc): { history: History; doc: CanvasDoc } | null {
  const previous = history.past[history.past.length - 1]
  if (previous === undefined) return null
  return {
    history: { past: history.past.slice(0, -1), future: [current, ...history.future] },
    doc: { ...previous, view: current.view },
  }
}

export function redo(history: History, current: CanvasDoc): { history: History; doc: CanvasDoc } | null {
  const next = history.future[0]
  if (next === undefined) return null
  return {
    history: { past: [...history.past, current], future: history.future.slice(1) },
    doc: { ...next, view: current.view },
  }
}

export function withView(doc: CanvasDoc, view: CanvasView): CanvasDoc {
  return { ...doc, view }
}

const MAX_NAME_CHARS = 120

/** Matches Rust's `canvas_name`. */
export function tidyName(raw: string): string {
  const name = raw.split(/\s+/).filter(Boolean).join(' ')
  return Array.from(name).slice(0, MAX_NAME_CHARS).join('')
}

export function matchCanvases(
  canvases: readonly CanvasSummary[],
  query: string,
): CanvasSummary[] {
  const q = query.trim()
  if (q === '') return [...canvases].sort((a, b) => b.updatedAt - a.updatedAt)
  return canvases
    .map((canvas) => ({ canvas, score: fuzzyMatch(canvas.name, q).score }))
    .filter((m) => m.score > 0)
    .sort((a, b) => b.score - a.score || b.canvas.updatedAt - a.canvas.updatedAt)
    .map((m) => m.canvas)
}

export function newCard(x: number, y: number, id: string = crypto.randomUUID()): CanvasCard {
  return { id, x: x - CARD_WIDTH / 2, y: y - 20, w: CARD_WIDTH, text: '' }
}

export function newHtmlCard(x: number, y: number, id: string = crypto.randomUUID()): CanvasCard {
  const w = HTML_CARD_WIDTH
  const h = HTML_CARD_HEIGHT
  return { id, x: x - w / 2, y: y - h / 2, w, h, kind: 'html', text: STARTER_HTML }
}

const ENTITIES: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', '#39': "'" }
const MAX_TITLE = 80

export function htmlTitle(html: string): string {
  const raw = /<title[^>]*>([\s\S]*?)<\/title>/i.exec(html)?.[1] ?? ''
  const title = raw
    .replace(/&(amp|lt|gt|quot|#39);/g, (_, name: string) => ENTITIES[name] ?? '')
    .replace(/\s+/g, ' ')
    .trim()
  return title === '' ? 'HTML card' : title.slice(0, MAX_TITLE)
}

export function withoutFit(card: CanvasCard): CanvasCard {
  const rest = { ...card }
  delete rest.fit
  return rest
}

/** Whether a card takes a height of its own: visuals, images and shaped notes do, plain notes follow their text. */
export const hasHeight = (card: CanvasCard): boolean => card.kind !== undefined || card.shape !== undefined

export const minHeightOf = (card: CanvasCard): number =>
  card.kind === 'deck' ? MIN_DECK_HEIGHT : card.kind === 'html' ? MIN_CARD_HEIGHT : MIN_SHAPE_HEIGHT

/** A hand resize, which ends fitting; plain notes take only the width. */
export function resizeCard(doc: CanvasDoc, id: string, w: number, h: number): CanvasDoc {
  const card = doc.cards.find((c) => c.id === id)
  if (!card || card.collapsed) return doc
  const width = clamp(w, MIN_CARD_WIDTH, MAX_CARD_WIDTH)
  const height = hasHeight(card) ? clamp(h, minHeightOf(card), MAX_CARD_HEIGHT) : undefined
  if (card.w === width && card.h === height && !card.fit) return doc
  const next = { ...withoutFit(card), w: width, ...(height === undefined ? {} : { h: height }) }
  return { ...doc, cards: doc.cards.map((c) => (c.id === id ? next : c)) }
}

/** Shapes the picked notes: a plain note takes the shape's size, a shaped one
 *  keeps its own; 'rect' makes them plain again. */
export function setCardsShape(doc: CanvasDoc, ids: readonly string[], shape: NoteShape | 'rect'): CanvasDoc {
  const picked = new Set(ids)
  const takes = (c: CanvasCard) =>
    picked.has(c.id) && c.kind === undefined && !c.collapsed && (c.shape ?? 'rect') !== shape
  if (!doc.cards.some(takes)) return doc
  const turn = (c: CanvasCard): CanvasCard => {
    if (shape !== 'rect') return c.shape ? { ...c, shape } : { ...c, shape, ...SHAPE_SIZE[shape] }
    const plain = { ...c }
    delete plain.shape
    delete plain.h
    return plain
  }
  return { ...doc, cards: doc.cards.map((c) => (takes(c) ? turn(c) : c)) }
}

/** Collapsing makes cards small squares that remember their size; opening gives it back. */
export function setCardsCollapsed(doc: CanvasDoc, ids: readonly string[], on: boolean): CanvasDoc {
  const picked = new Set(ids)
  const takes = (c: CanvasCard) => picked.has(c.id) && !!c.collapsed !== on
  if (!doc.cards.some(takes)) return doc
  const turn = (c: CanvasCard): CanvasCard => {
    if (on) {
      const remembered = c.h === undefined ? { w: c.w } : { w: c.w, h: c.h }
      return { ...c, collapsed: remembered, w: COLLAPSED_SIZE, h: COLLAPSED_SIZE }
    }
    const open = { ...c, w: c.collapsed?.w ?? c.w, h: c.collapsed?.h }
    delete open.collapsed
    if (open.h === undefined) delete open.h
    return open
  }
  return { ...doc, cards: doc.cards.map((c) => (takes(c) ? turn(c) : c)) }
}

/** Shrinks cards as far as they go: sized ones to a small square, plain notes
 *  to their narrowest. */
export function shrinkCards(doc: CanvasDoc, ids: readonly string[]): CanvasDoc {
  const picked = new Set(ids)
  const small = (c: CanvasCard): CanvasCard => {
    const rest = withoutFit(c)
    return hasHeight(c) ? { ...rest, w: SMALL_SQUARE, h: SMALL_SQUARE } : { ...rest, w: MIN_CARD_WIDTH }
  }
  const takes = (c: CanvasCard) => {
    if (!picked.has(c.id) || c.collapsed) return false
    const to = small(c)
    return !!c.fit || to.w !== c.w || to.h !== c.h
  }
  if (!doc.cards.some(takes)) return doc
  return { ...doc, cards: doc.cards.map((c) => (takes(c) ? small(c) : c)) }
}

export function setCardsFit(doc: CanvasDoc, ids: readonly string[], on: boolean): CanvasDoc {
  const picked = new Set(ids)
  const takes = (c: CanvasCard) => picked.has(c.id) && c.kind !== 'image' && c.kind !== 'deck' && !!c.fit !== on
  if (!doc.cards.some(takes)) return doc
  const turn = (c: CanvasCard): CanvasCard => (on ? { ...c, fit: true } : withoutFit(c))
  return { ...doc, cards: doc.cards.map((c) => (takes(c) ? turn(c) : c)) }
}

/** Fit all to content: on fits every card, off clears every card's fit. */
export function setFitAll(doc: CanvasDoc, on: boolean): CanvasDoc {
  const switched = setCardsFit(
    doc,
    doc.cards.map((c) => c.id),
    on,
  )
  if (!!doc.fitAll === on) return switched
  if (on) return { ...switched, fitAll: true }
  const rest = { ...switched }
  delete rest.fitAll
  return rest
}

/** Grows a card that fits its content to at least this size; notes take only the width. */
export function growCard(doc: CanvasDoc, id: string, w: number, h?: number): CanvasDoc {
  const card = doc.cards.find((c) => c.id === id)
  if (!card?.fit || card.collapsed) return doc
  const width = clamp(Math.max(card.w, w), MIN_CARD_WIDTH, MAX_CARD_WIDTH)
  const height =
    card.kind === 'html' && h !== undefined
      ? clamp(Math.max(card.h ?? HTML_CARD_HEIGHT, h), MIN_CARD_HEIGHT, MAX_CARD_HEIGHT)
      : card.h
  if (width === card.w && height === card.h) return doc
  return updateCard(doc, id, height === undefined ? { w: width } : { w: width, h: height })
}

export function toCanvas(view: CanvasView, sx: number, sy: number): { x: number; y: number } {
  return { x: (sx - view.x) / view.k, y: (sy - view.y) / view.k }
}

export function zoomAt(view: CanvasView, sx: number, sy: number, factor: number): CanvasView {
  const k = clamp(view.k * factor, MIN_ZOOM, MAX_ZOOM)
  return { x: sx - ((sx - view.x) * k) / view.k, y: sy - ((sy - view.y) * k) / view.k, k }
}
