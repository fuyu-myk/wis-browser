/**
 * Cmd+F on the canvas, or inside the table, reader or extracted page selected
 * when it was pressed: the find bar's state, each canvas match marked on the
 * elements that draw it (`data-found`), and the view taken to each in turn.
 */

import { useEffect, useMemo, useRef, useState } from 'react'

import { isKeyFrom } from '@/features/canvas/components/CanvasHtml'
import type { CanvasCard, CanvasDoc } from '@/features/canvas/lib/canvas'
import { deckUnit, shownSlide } from '@/features/canvas/lib/canvasDeck'
import { findOnCanvas, type Found } from '@/features/canvas/lib/canvasFind'
import { shownSheet } from '@/features/canvas/lib/canvasTable'
import {
  findInDeck,
  findInLines,
  pageCache,
  pageStart,
  type PageAt,
  type PageCache,
  type PageFinds,
} from '@/features/canvas/lib/deckFind'
import {
  findCache,
  findInTable,
  startAt,
  type CellAt,
  type CellFinds,
  type FindCache,
} from '@/features/canvas/lib/tableFind'
import { foldQuery } from '@/features/canvas/lib/textFind'

export interface FindHost {
  els: {
    cards: ReadonlyMap<string, HTMLElement>
    frames: ReadonlyMap<string, HTMLElement>
    edges: ReadonlyMap<string, readonly SVGGraphicsElement[]>
  }
  go: (found: Found) => void
  sheet: (id: string, at: number) => void
  flip: (id: string, at: number) => void
  show: (id: string) => void
  /** Gives the keys back to the canvas. */
  done: () => void
}

export interface CanvasFind {
  open: boolean
  /** Counts each Cmd+F, so the bar takes the keys again. */
  summoned: number
  query: string
  html: boolean
  /** Whether the canvas has HTML cards to search. */
  hasHtml: boolean
  scope: { id: string; name: string; noun: string } | null
  matches: readonly Found[]
  inCard: CellFinds | PageFinds | null
  count: number
  more: boolean
  hidden: number
  /** The match shown, or -1. */
  current: number
  show: (card?: string) => void
  close: () => void
  search: (query: string) => void
  includeHtml: (on: boolean) => void
  step: (by: 1 | -1) => void
  /** Searches the whole canvas again. */
  widen: () => void
}

interface InCard {
  cells: readonly CellAt[]
  pages: readonly PageAt[]
  hidden: number
  more: boolean
}

type Results = InCard & { canvas: readonly Found[] }

interface Caches {
  table: FindCache
  pages: PageCache
}

type Searched = Pick<CanvasCard, 'table' | 'deck' | 'image' | 'lines'>

const NO_MATCHES: readonly Found[] = []
const NOTHING: Results = { canvas: NO_MATCHES, cells: [], pages: [], hidden: 0, more: false }
const caches = (): Caches => ({ table: findCache(), pages: pageCache() })

/** The card with `id`, when find can search inside it. */
function inside(doc: CanvasDoc, id: string | null | undefined): CanvasCard | undefined {
  const card = id ? doc.cards.find((c) => c.id === id) : undefined
  const searchable = card?.table || card?.deck || (card?.image && card.caption && card.lines)
  return searchable && card.collapsed === undefined ? card : undefined
}

function nounOf(card: CanvasCard): string {
  if (card.table) return 'table'
  if (card.deck) return deckUnit(card.deck) === 'slide' ? 'deck' : 'document'
  return 'page'
}

function scopeOf(card: CanvasCard): { id: string; name: string; noun: string } {
  const noun = nounOf(card)
  return { id: card.id, name: card.text || `${noun[0].toUpperCase()}${noun.slice(1)}`, noun }
}

function searchInside({ table, deck, image, lines }: Searched, query: string, cache: Caches): InCard {
  if (table) return { ...findInTable(table, query, cache.table), pages: [] }
  const { found, more } = deck
    ? findInDeck(deck, query, cache.pages)
    : findInLines(lines ?? [], image ? image.w / image.h : 1, query, cache.pages)
  return { cells: [], pages: found, hidden: 0, more }
}

function resultsOf(doc: CanvasDoc, card: CanvasCard | undefined, query: string, html: boolean, cache: Caches): Results {
  if (card) return { ...searchInside(card, query, cache), canvas: NO_MATCHES }
  return { ...NOTHING, canvas: findOnCanvas(doc, query, html) }
}

function elementsOf(els: FindHost['els'], found: Found): ReadonlyArray<HTMLElement | SVGGraphicsElement> {
  if (found.kind === 'edge') return els.edges.get(found.id) ?? []
  const el = (found.kind === 'card' ? els.cards : els.frames).get(found.id)
  return el ? [el] : []
}

export function useCanvasFind(doc: CanvasDoc, host: FindHost): CanvasFind {
  const latest = useRef(host)
  latest.current = host
  const [open, setOpen] = useState(false)
  const [summoned, setSummoned] = useState(0)
  const [query, setQuery] = useState('')
  const [html, setHtml] = useState(false)
  const [index, setIndex] = useState(0)
  const [scope, setScope] = useState<string | null>(null)
  const [widened, setWidened] = useState<string | null>(null)
  const [seq, setSeq] = useState(0)
  const [cache, setCache] = useState<Caches>(caches)
  const hasHtml = doc.cards.some((c) => c.kind === 'html')
  const searched = html && hasHtml
  const scoped = inside(doc, scope)
  if (scope !== null && !scoped) setScope(null)
  const { table, deck, image, lines } = scoped ?? {}
  const within = useMemo(
    () => (open && (table || deck || image) ? searchInside({ table, deck, image, lines }, query, cache) : null),
    [open, table, deck, image, lines, query, cache],
  )
  const onCanvas = useMemo(
    () => (open && !within ? findOnCanvas(doc, query, searched) : NO_MATCHES),
    [open, within, doc, query, searched],
  )
  const results: Results = within ? { ...within, canvas: NO_MATCHES } : { ...NOTHING, canvas: onCanvas }
  const count = within ? within.cells.length + within.pages.length : onCanvas.length
  const current = count === 0 ? -1 : Math.min(index, count - 1)
  const inCard = useMemo((): CellFinds | PageFinds | null => {
    if (!within) return null
    if (table) return { cells: within.cells, current: within.cells[current] ?? null, seq }
    return { found: within.pages, current: within.pages[current] ?? null, query: foldQuery(query), seq }
  }, [within, table, current, query, seq])

  useEffect(() => {
    const marked = onCanvas.flatMap((found) => elementsOf(latest.current.els, found))
    for (const el of marked) el.dataset.found = ''
    return () => {
      for (const el of marked) delete el.dataset.found
    }
  }, [onCanvas])
  useEffect(() => {
    const shown = current < 0 || !onCanvas[current] ? [] : elementsOf(latest.current.els, onCanvas[current])
    for (const el of shown) el.dataset.found = 'current'
    return () => {
      for (const el of shown) if (el.dataset.found === 'current') el.dataset.found = ''
    }
  }, [onCanvas, current])
  useEffect(() => {
    const onMessage = (e: MessageEvent) => {
      if (!isKeyFrom(e, document.activeElement, 'find')) return
      setOpen(true)
      setScope(null)
      setIndex(0)
      setSummoned((n) => n + 1)
    }
    window.addEventListener('message', onMessage)
    return () => window.removeEventListener('message', onMessage)
  }, [])

  const goTo = (found: Results, at: number, card: CanvasCard | undefined) => {
    const host = latest.current
    if (!card) {
      if (found.canvas[at]) host.go(found.canvas[at])
      return
    }
    const cell = found.cells[at]
    const page = found.pages[at]
    if (!cell && !page) return
    if (cell && card.table && shownSheet(card.table) !== cell.sheet) host.sheet(card.id, cell.sheet)
    if (page && card.deck && shownSlide(card.deck) !== page.slide) host.flip(card.id, page.slide)
    host.show(card.id)
    setSeq((n) => n + 1)
  }
  const first = (q: string, withHtml: boolean, id: string | null) => {
    const card = inside(doc, id)
    const found = resultsOf(doc, card, q, withHtml && hasHtml, cache)
    const at = card?.table
      ? startAt(found.cells, shownSheet(card.table))
      : card?.deck
        ? pageStart(found.pages, shownSlide(card.deck))
        : 0
    setIndex(at)
    goTo(found, at, card)
  }
  return {
    open,
    summoned,
    query,
    html,
    hasHtml,
    scope: scoped ? scopeOf(scoped) : null,
    matches: results.canvas,
    inCard,
    count,
    more: results.more,
    hidden: results.hidden,
    current,
    show(card) {
      const id = inside(doc, card)?.id ?? null
      setOpen(true)
      setSummoned((n) => n + 1)
      if (id !== widened) setWidened(null)
      if (open && (id === (scoped?.id ?? null) || (!scoped && id === widened))) return
      setScope(id)
      if (id !== null || open) first(query, html, id)
    },
    close() {
      setOpen(false)
      setIndex(0)
      setScope(null)
      setWidened(null)
      setCache(caches())
      latest.current.done()
    },
    search(q) {
      setQuery(q)
      first(q, html, scoped?.id ?? null)
    },
    includeHtml(on) {
      setHtml(on)
      first(query, on, null)
    },
    step(by) {
      if (count === 0) return
      const next = (current + by + count) % count
      setIndex(next)
      goTo(results, next, scoped)
    },
    widen() {
      setWidened(scoped?.id ?? null)
      setScope(null)
      first(query, html, null)
    },
  }
}
