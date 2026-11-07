import { useCallback, useEffect, useLayoutEffect, useRef, type MutableRefObject } from 'react'

import { growCard, HTML_CARD_HEIGHT, type CanvasCard, type CanvasDoc } from '@/features/canvas/lib/canvas'
import { FREE_GUARD, growth, holdGrown, readSizeReport, type FitGuard, type SizeReport } from '@/features/canvas/lib/canvasFit'
import { SIDE_SCROLLERS } from '@/features/canvas/lib/canvasWheel'

/** How far a drawn note's content reaches past its width. */
function noteOverflow(card: HTMLElement): number {
  let most = 0
  for (const el of card.querySelectorAll<HTMLElement>(`${SIDE_SCROLLERS}, .kb-ai-md`)) {
    most = Math.max(most, el.scrollWidth - el.clientWidth)
  }
  return most
}

/** A report holds only for the card size it was measured at. */
interface Report {
  report: SizeReport
  w: number
  h: number
  used: boolean
}

/** A guard holds only while the card is as the guard left it. */
interface Guarded {
  text: string
  w: number
  h: number
  guard: FitGuard
}

/** 
 * Sizes the cards to show all they hold, until one is resized by hand.
 * Returns `refit`, which measures a card afresh.
 */
export function useCardFit(
  doc: CanvasDoc,
  cardEls: MutableRefObject<Map<string, HTMLElement>>,
  sizing: MutableRefObject<{ id: string } | null>,
  onFit: (grow: (doc: CanvasDoc) => CanvasDoc) => void,
): (id: string) => void {
  const docRef = useRef(doc)
  docRef.current = doc
  const fit = useRef(onFit)
  fit.current = onFit
  const fitted = useRef(new Map<string, string>())
  const reports = useRef(new Map<string, Report>())
  const guards = useRef(new Map<string, Guarded>())
  const owners = useRef(new WeakMap<object, string>())
  const strangers = useRef(new WeakSet<object>())

  const grown = (current: CanvasDoc, id: string): CanvasDoc => {
    const card = current.cards.find((c) => c.id === id)
    const pending = reports.current.get(id)
    const h = card?.h ?? HTML_CARD_HEIGHT
    if (!card?.fit || card.kind !== 'html' || card.collapsed || !pending || pending.used || sizing.current?.id === id)
      return current
    if (pending.w !== card.w || pending.h !== h) return current
    pending.used = true
    const kept = guards.current.get(id)
    const same = kept !== undefined && kept.text === card.text && kept.w === card.w && kept.h === h
    const { dw, dh, guard } = growth(pending.report, same ? kept.guard : FREE_GUARD)
    const next = dw === 0 && dh === 0 ? current : growCard(current, id, card.w + dw, h + dh)
    const after = next.cards.find((c) => c.id === id) ?? card
    guards.current.set(id, { text: card.text, w: after.w, h: after.h ?? h, guard })
    return next
  }

  const fitNote = (current: CanvasDoc, card: CanvasCard): CanvasDoc => {
    const key = `${card.w}:${card.text}`
    const el = cardEls.current.get(card.id)
    if (fitted.current.get(card.id) === key || !el?.querySelector('.kb-ai-md')) return current
    fitted.current.set(card.id, key)
    const over = noteOverflow(el)
    return over > 1 ? growCard(current, card.id, Math.ceil(card.w + over)) : current
  }

  const fitOne = (current: CanvasDoc, card: CanvasCard): CanvasDoc =>
    !card.fit ? current : card.kind === 'html' ? grown(current, card.id) : fitNote(current, card)

  const drawnHeight = (card: CanvasCard) =>
    card.kind === 'html' ? (card.h ?? HTML_CARD_HEIGHT) : (cardEls.current.get(card.id)?.offsetHeight ?? 0)
  const grow = (update: (current: CanvasDoc) => CanvasDoc) =>
    fit.current((current) => holdGrown(current, update(current), drawnHeight))

  const forget = (id: string) => {
    fitted.current.delete(id)
    guards.current.delete(id)
    const latest = reports.current.get(id)
    if (latest) latest.used = false
  }

  useLayoutEffect(() => {
    const present = new Set(doc.cards.map((c) => c.id))
    const fitting = new Set(doc.cards.filter((c) => c.fit).map((c) => c.id))
    for (const id of reports.current.keys()) if (!present.has(id)) reports.current.delete(id)
    for (const id of [...guards.current.keys(), ...fitted.current.keys()]) if (!fitting.has(id)) forget(id)
    if (fitting.size > 0) grow((current) => current.cards.reduce(fitOne, current))
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [doc, cardEls])

  useEffect(() => {
    const ownerOf = (source: object): string | null => {
      const known = owners.current.get(source)
      if (known !== undefined) return known
      if (strangers.current.has(source)) return null
      for (const card of docRef.current.cards) {
        if (card.kind !== 'html') continue
        if (cardEls.current.get(card.id)?.querySelector('iframe')?.contentWindow !== source) continue
        owners.current.set(source, card.id)
        return card.id
      }
      strangers.current.add(source)
      return null
    }
    const onMessage = (e: MessageEvent) => {
      const report = readSizeReport(e.data)
      const id = report && e.source ? ownerOf(e.source) : null
      const shown = id === null ? undefined : docRef.current.cards.find((c) => c.id === id)
      if (!report || !shown) return
      reports.current.set(shown.id, { report, w: shown.w, h: shown.h ?? HTML_CARD_HEIGHT, used: false })
      grow((current) => grown(current, shown.id))
    }
    window.addEventListener('message', onMessage)
    return () => window.removeEventListener('message', onMessage)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [cardEls])

  return useCallback((id: string) => {
    forget(id)
    grow((current) => {
      const card = current.cards.find((c) => c.id === id)
      return card ? fitOne(current, card) : current
    })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])
}
