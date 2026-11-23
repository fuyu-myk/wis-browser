/**
 * Cmd+F on the canvas, or inside the table selected when it was pressed: the
 * find bar's state, each canvas match marked on the elements that draw it
 * (`data-found`), and the view taken to each in turn.
 */

import { useEffect, useMemo, useRef, useState } from 'react'

import { isKeyFrom } from '@/features/canvas/components/CanvasHtml'
import type { CanvasCard, CanvasDoc } from '@/features/canvas/lib/canvas'
import { findOnCanvas, type Found } from '@/features/canvas/lib/canvasFind'
import { shownSheet } from '@/features/canvas/lib/canvasTable'
import {
  findCache,
  findInTable,
  startAt,
  type CellAt,
  type CellFinds,
  type FindCache,
} from '@/features/canvas/lib/tableFind'

export interface FindHost {
  els: {
    cards: ReadonlyMap<string, HTMLElement>
    frames: ReadonlyMap<string, HTMLElement>
    edges: ReadonlyMap<string, readonly SVGGraphicsElement[]>
  }
  go: (found: Found) => void
  sheet: (id: string, at: number) => void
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
  scope: { id: string; name: string } | null
  matches: readonly Found[]
  inCard: CellFinds | null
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

interface Results {
  canvas: readonly Found[]
  cells: readonly CellAt[]
  hidden: number
  more: boolean
}

const NO_MATCHES: readonly Found[] = []
const NOTHING: Results = { canvas: NO_MATCHES, cells: [], hidden: 0, more: false }

/** The card with `id`, when find can search inside it. */
function inside(doc: CanvasDoc, id: string | null | undefined): CanvasCard | undefined {
  const card = id ? doc.cards.find((c) => c.id === id) : undefined
  return card?.table && card.collapsed === undefined ? card : undefined
}

function resultsOf(
  doc: CanvasDoc,
  card: CanvasCard | undefined,
  query: string,
  html: boolean,
  cache: FindCache,
): Results {
  if (!card?.table) return { ...NOTHING, canvas: findOnCanvas(doc, query, html) }
  const { cells, hidden, more } = findInTable(card.table, query, cache)
  return { canvas: [], cells, hidden, more }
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
  const [cache, setCache] = useState<FindCache>(findCache)
  const hasHtml = doc.cards.some((c) => c.kind === 'html')
  const searched = html && hasHtml
  const scoped = inside(doc, scope)
  if (scope !== null && !scoped) setScope(null)
  const table = scoped?.table
  const inTable = useMemo(() => (open && table ? findInTable(table, query, cache) : null), [open, table, query, cache])
  const onCanvas = useMemo(
    () => (open && !table ? findOnCanvas(doc, query, searched) : NO_MATCHES),
    [open, table, doc, query, searched],
  )
  const results: Results = inTable ? { canvas: NO_MATCHES, ...inTable } : { ...NOTHING, canvas: onCanvas }
  const count = inTable ? inTable.cells.length : onCanvas.length
  const current = count === 0 ? -1 : Math.min(index, count - 1)
  const inCard = useMemo(
    () => (inTable ? { cells: inTable.cells, current: inTable.cells[current] ?? null, seq } : null),
    [inTable, current, seq],
  )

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
    if (!card?.table) {
      if (found.canvas[at]) latest.current.go(found.canvas[at])
      return
    }
    const cell = found.cells[at]
    if (!cell) return
    if (shownSheet(card.table) !== cell.sheet) latest.current.sheet(card.id, cell.sheet)
    latest.current.show(card.id)
    setSeq((n) => n + 1)
  }
  const first = (q: string, withHtml: boolean, id: string | null) => {
    const card = inside(doc, id)
    const found = resultsOf(doc, card, q, withHtml && hasHtml, cache)
    const at = card?.table ? startAt(found.cells, shownSheet(card.table)) : 0
    setIndex(at)
    goTo(found, at, card)
  }
  return {
    open,
    summoned,
    query,
    html,
    hasHtml,
    scope: scoped ? { id: scoped.id, name: scoped.text || 'Table' } : null,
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
      setCache(findCache())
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
