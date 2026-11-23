/** Find on the canvas: what a query matches, in reading order, and where each match is. */

import { parseMarkdown, type Block, type Span } from '@/features/ai/lib/markdown'
import type { Box, CanvasCard, CanvasDoc } from '@/features/canvas/lib/canvas'
import { chosenBoxes } from '@/features/canvas/lib/canvasZoom'

export interface Found {
  kind: 'card' | 'frame' | 'edge'
  id: string
}

export const spansText = (spans: readonly Span[]): string => spans.map((s) => s.text).join('')

function blockText(block: Block): string {
  switch (block.kind) {
    case 'paragraph':
    case 'heading':
      return spansText(block.spans)
    case 'code':
      return block.text
    case 'list':
      return block.items.map((item) => spansText(item.spans)).join('\n')
    case 'quote':
      return block.lines.map(spansText).join('\n')
    case 'table':
      return [block.header, ...block.rows].map((row) => row.map(spansText).join(' ')).join('\n')
    case 'rule':
      return ''
  }
}

export function plainText(markdown: string): string {
  return parseMarkdown(markdown).map(blockText).join('\n')
}

export const fold = (text: string): string => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()

const folded = new WeakMap<CanvasCard, string>()
function cardText(card: CanvasCard): string {
  let text = folded.get(card)
  if (text === undefined) {
    text = fold(card.kind === undefined ? plainText(card.text) : card.text)
    folded.set(card, text)
  }
  return text
}

/** Matches top to bottom, then left to right; HTML cards' source only with `html`. */
export function findOnCanvas(doc: CanvasDoc, query: string, html: boolean): Found[] {
  if (query.trim() === '') return []
  const q = fold(query)
  const cards = new Map(doc.cards.map((c) => [c.id, c]))
  const hits: Array<Found & { x: number; y: number }> = []
  for (const card of doc.cards) {
    if ((html || card.kind !== 'html') && cardText(card).includes(q)) {
      hits.push({ kind: 'card', id: card.id, x: card.x, y: card.y })
    }
  }
  for (const frame of doc.frames) {
    if (fold(frame.title).includes(q)) hits.push({ kind: 'frame', id: frame.id, x: frame.x, y: frame.y })
  }
  for (const edge of doc.edges) {
    const [a, b] = [cards.get(edge.from), cards.get(edge.to)]
    if (a && b && edge.label && fold(edge.label).includes(q)) {
      hits.push({ kind: 'edge', id: edge.id, x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 })
    }
  }
  return hits.sort((a, b) => a.y - b.y || a.x - b.x).map(({ kind, id }) => ({ kind, id }))
}

export function foundBoxes(doc: CanvasDoc, boxOf: (card: CanvasCard) => Box, found: Found): Box[] {
  if (found.kind === 'card') return chosenBoxes(doc, boxOf, new Set([found.id]), null)
  return chosenBoxes(doc, boxOf, new Set(), { kind: found.kind, id: found.id })
}
