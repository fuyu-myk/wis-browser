/**
 * Cmd+F on the canvas: the find bar's state, each match marked on the
 * elements that draw it (`data-found`), and the view taken to each in turn.
 */

import { useEffect, useMemo, useRef, useState } from 'react'

import { isKeyFrom } from '@/features/canvas/components/CanvasHtml'
import type { CanvasDoc } from '@/features/canvas/lib/canvas'
import { findOnCanvas, type Found } from '@/features/canvas/lib/canvasFind'

export interface FindHost {
  els: {
    cards: ReadonlyMap<string, HTMLElement>
    frames: ReadonlyMap<string, HTMLElement>
    edges: ReadonlyMap<string, readonly SVGGraphicsElement[]>
  }
  go: (found: Found) => void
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
  matches: readonly Found[]
  /** The match shown, or -1. */
  current: number
  show: () => void
  close: () => void
  search: (query: string) => void
  includeHtml: (on: boolean) => void
  step: (by: 1 | -1) => void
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
  const hasHtml = doc.cards.some((c) => c.kind === 'html')
  const searched = html && hasHtml
  const matches = useMemo(() => (open ? findOnCanvas(doc, query, searched) : []), [open, doc, query, searched])
  const current = matches.length === 0 ? -1 : Math.min(index, matches.length - 1)

  useEffect(() => {
    const marked = matches.flatMap((found) => elementsOf(latest.current.els, found))
    for (const el of marked) el.dataset.found = ''
    return () => {
      for (const el of marked) delete el.dataset.found
    }
  }, [matches])
  useEffect(() => {
    const shown = current < 0 ? [] : elementsOf(latest.current.els, matches[current])
    for (const el of shown) el.dataset.found = 'current'
    return () => {
      for (const el of shown) if (el.dataset.found === 'current') el.dataset.found = ''
    }
  }, [matches, current])
  useEffect(() => {
    const onMessage = (e: MessageEvent) => {
      if (!isKeyFrom(e, document.activeElement, 'find')) return
      setOpen(true)
      setSummoned((n) => n + 1)
    }
    window.addEventListener('message', onMessage)
    return () => window.removeEventListener('message', onMessage)
  }, [])

  const first = (q: string, withHtml: boolean) => {
    setIndex(0)
    const found = findOnCanvas(doc, q, withHtml && hasHtml)[0]
    if (found) latest.current.go(found)
  }
  return {
    open,
    summoned,
    query,
    html,
    hasHtml,
    matches,
    current,
    show() {
      setOpen(true)
      setSummoned((n) => n + 1)
    },
    close() {
      setOpen(false)
      setIndex(0)
      latest.current.done()
    },
    search(q) {
      setQuery(q)
      first(q, html)
    },
    includeHtml(on) {
      setHtml(on)
      first(query, on)
    },
    step(by) {
      if (matches.length === 0) return
      const next = (current + by + matches.length) % matches.length
      setIndex(next)
      latest.current.go(matches[next])
    },
  }
}
