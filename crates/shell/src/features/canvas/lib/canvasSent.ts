/**
 * Items sent to a canvas from a page: a link, the page itself, or a quote
 * from it. Rust keeps them in the canvas's `inbox` until a tab opens it, or
 * hands them to a tab showing it; either way they become note cards here.
 */

import type { SentItem } from '@/bindings/types'
import { CARD_WIDTH, MAX_CARD_TEXT, type Box, type CanvasCard } from '@/features/canvas/lib/canvas'
import { estimateHeight } from '@/features/canvas/lib/canvasAgent'
import { clearShift } from '@/features/canvas/lib/canvasLayout'

export type { SentItem }

const QUOTE_WIDTH = 360
const GAP = 24
const MAX_URL = 4096
const MAX_TITLE = 500
/** How much looking for a clear spot may cost. */
const PROBES = 200_000

/** A web address as the URL parser writes it, or null. */
function web(url: unknown): string | null {
  if (typeof url !== 'string') return null
  try {
    const parsed = new URL(url)
    const ok = (parsed.protocol === 'http:' || parsed.protocol === 'https:') && parsed.href.length <= MAX_URL
    return ok ? parsed.href : null
  } catch {
    return null
  }
}

const cut = (text: string, max = MAX_CARD_TEXT) => text.slice(0, max)

export function readSent(raw: unknown): SentItem | null {
  if (typeof raw !== 'object' || raw === null) return null
  const { kind, url: given, text, title } = raw as Record<string, unknown>
  const url = web(given)
  if (url === null) return null
  if (kind === 'link' && typeof text === 'string') return { kind, url, text: cut(text) }
  if (kind === 'page' && typeof title === 'string') return { kind, url, title: cut(title, MAX_TITLE) }
  if (kind === 'quote' && typeof text === 'string' && text.trim() !== '' && typeof title === 'string') {
    return { kind, url, text: cut(text), title: cut(title, MAX_TITLE) }
  }
  return null
}

/**
 * Where an item for `canvas` goes: on the canvas shown, held for the one
 * loading, or back to Rust to keep. 
 */
export function routeSent(canvas: string, shown: string | null, loading: string | null): 'place' | 'hold' | 'keep' {
  if (canvas === shown) return 'place'
  return canvas === loading ? 'hold' : 'keep'
}

/** The items waiting in a stored document; parsed only when it has any. */
export function readInbox(raw: string): SentItem[] {
  if (!raw.includes('"inbox"')) return []
  try {
    const inbox: unknown = (JSON.parse(raw) as { inbox?: unknown }).inbox
    return Array.isArray(inbox) ? inbox.map(readSent).filter((item) => item !== null) : []
  } catch {
    return []
  }
}

/** Link text the canvas's Markdown reads whole: one line, no square brackets. */
const label = (text: string) =>
  cut(text.replace(/\s+/g, ' ').replace(/\[/g, '(').replace(/\]/g, ')').trim(), MAX_TITLE)
const destination = (url: string) =>
  url.replace(/\(/g, '%28').replace(/\)/g, '%29').replace(/ /g, '%20').replace(/</g, '%3C').replace(/>/g, '%3E')

function link(text: string, url: string): string {
  return `[${label(text) || new URL(url).hostname}](${destination(url)})`
}

export function sentText(item: SentItem): string {
  if (item.kind === 'link') return link(item.text, item.url)
  if (item.kind === 'page') return link(item.title, item.url)
  const source = link(item.title, item.url)
  const quote = item.text
    .split('\n')
    .map((text) => `> ${text}`.trimEnd())
    .join('\n')
  return `${quote.slice(0, Math.max(0, MAX_CARD_TEXT - source.length - 2))}\n\n${source}`
}

/**
 * Notes for sent items, in a column centred on a point, or as near it as
 * keeps clear of the `taken` boxes.
 */
export function sentCards(
  items: readonly SentItem[],
  at: { x: number; y: number },
  taken: readonly Box[],
  newId: () => string = () => crypto.randomUUID(),
): CanvasCard[] {
  const cards = items.map((item): CanvasCard => {
    const w = item.kind === 'quote' ? QUOTE_WIDTH : CARD_WIDTH
    return { id: newId(), x: at.x - w / 2, y: 0, w, text: sentText(item) }
  })
  const heights = cards.map(estimateHeight)
  let y = at.y - (heights.reduce((sum, h) => sum + h, 0) + GAP * (cards.length - 1)) / 2
  const column = cards.map((card, i) => {
    const placed = { ...card, y }
    y += heights[i] + GAP
    return placed
  })
  const boxes = column.map((card, i) => ({ x: card.x, y: card.y, w: card.w, h: heights[i] }))
  const { dx, dy } = clearShift(boxes, taken, { probes: PROBES })
  return column.map((card) => ({ ...card, x: card.x + dx, y: card.y + dy }))
}
