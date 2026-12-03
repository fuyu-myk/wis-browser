/**
 * Chrome side of a page's `alert`, `confirm` and `prompt` (macOS). Rust holds
 * the dialog and emits `wis-page-dialog-request` for one window; this shows
 * the `overlay-pagedialog` card at the top centre of that tab's pane, one at a
 * time.
 */

import { useEffect, useRef, type RefObject } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { emit, listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'

import { commands } from '@/bindings/commands'
import type { TabId } from '@/bindings/types'
import { holdTabClose } from '@/features/tabs/lib/tabClose'
import { BROWSER_STATE_KEY, useBrowserState } from '@/hooks/useBrowserState'
import { useOverlay } from '@/hooks/useOverlay'
import { watchLayout } from '@/lib/layoutWatch'

const REQUEST_EVENT = 'wis-page-dialog-request'
const REVEAL_EVENT = 'wis-page-dialog-reveal'
export const DISMISS_EVENT = 'wis-page-dialog-dismiss'
export const SHOW_EVENT = 'wis-pagedialog-show'
export const HIDE_EVENT = 'wis-pagedialog-hide'
export const CLOSE_EVENT = 'wis-pagedialog-close'
export const READY_EVENT = 'wis-pagedialog-ready'
export const SIZE_EVENT = 'wis-pagedialog-size'

const CARD_W = 420
const START_H = 140
const EXIT_MS = 160
const MARGIN = 10
const TAB_PREFIX = 'tab-'

export interface PageDialogRequest {
  requestId: number
  window: string
  /** The tab's webview label. */
  tab: string
  kind: 'alert' | 'confirm' | 'prompt' | 'leave'
  message: string
  defaultText: string | null
  /** The asking frame's host; null for one without. */
  host: string | null
  /** A frame from another site asked, not the page. */
  embedded: boolean
  offerStop: boolean
  closing: boolean
  /** The chrome may bring the closing tab forward to ask. */
  bring: boolean
}

/** A tab whose leave card waits out of view: brought forward when `bring`, else shown over the content area. */
interface RevealRequest {
  window: string
  tab: string
  bring: boolean
}

/** A card's signal to the chrome, scoped to its window. */
export interface PageDialogSignal {
  window: string
  requestId: number
  height?: number
}

/** `paneKey` changes whenever the panes on screen do. */
export function usePageDialogOverlay(hostRef: RefObject<HTMLElement>, paneKey: string): void {
  const overlay = useOverlay('pagedialog')
  const queueRef = useRef<PageDialogRequest[]>([])
  const shownRef = useRef<number | null>(null)
  const heightsRef = useRef(new Map<number, number>())
  const reconsiderRef = useRef<() => void>(() => undefined)
  const { data: state } = useBrowserState()
  const stateRef = useRef(state)
  stateRef.current = state
  const qc = useQueryClient()

  useEffect(() => {
    let cancelled = false
    const unlistens: UnlistenFn[] = []
    const keep = (fn: UnlistenFn) => (cancelled ? fn() : unlistens.push(fn))
    const own = getCurrentWindow().label
    const heights = heightsRef.current

    const paneOf = (req: PageDialogRequest) => {
      const id = req.tab.startsWith(TAB_PREFIX) ? req.tab.slice(TAB_PREFIX.length) : null
      return id
        ? hostRef.current?.querySelector<HTMLElement>(`[data-pane-webview][data-pane-leaf="${CSS.escape(id)}"]`)
        : null
    }

    const rectIn = (area: HTMLElement, req: PageDialogRequest) => {
      const r = area.getBoundingClientRect()
      const width = Math.min(CARD_W, r.width - 2 * MARGIN)
      const height = Math.min(heights.get(req.requestId) ?? START_H, r.height - 2 * MARGIN)
      if (width < 160 || height < 60) return null
      return { x: r.x + (r.width - width) / 2, y: r.y + MARGIN, width, height }
    }

    const rectFor = (req: PageDialogRequest) => {
      const pane = paneOf(req)
      const inPane = pane ? rectIn(pane, req) : null
      if (inPane || !req.closing || !hostRef.current) return inPane
      return rectIn(hostRef.current, req)
    }

    const tabOf = (label: string) =>
      label.startsWith(TAB_PREFIX) ? (label.slice(TAB_PREFIX.length) as TabId) : null

    const bringForward = async (id: TabId) => {
      const current = stateRef.current
      const tab = current?.tabs.find((t) => t.id === id)
      if (tab && tab.workspace_id !== current?.active_workspace_id) {
        await commands.setActiveWorkspace(tab.workspace_id).catch(() => undefined)
      }
      await commands.setActiveTab(id).catch(() => undefined)
      void qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY })
    }

    const unanswered = (req: PageDialogRequest) =>
      commands.pageDialogRespond(req.requestId, req.kind === 'leave', null, false).catch(() => undefined)

    const forget = (requestId: number) => {
      queueRef.current = queueRef.current.filter((r) => r.requestId !== requestId)
      heights.delete(requestId)
    }

    const reconsider = async () => {
      const shown = queueRef.current.find((r) => r.requestId === shownRef.current)
      if (shown) {
        const rect = rectFor(shown)
        if (rect) {
          void overlay.show(rect).catch(() => undefined)
          return
        }
        shownRef.current = null
        void emit(HIDE_EVENT, { window: own, requestId: shown.requestId })
        await overlay.hide().catch(() => undefined)
      }

      const next = queueRef.current.find((r) => rectFor(r) !== null)
      const rect = next ? rectFor(next) : null
      if (!next || !rect || shownRef.current !== null) return
      shownRef.current = next.requestId
      try {
        await overlay.show(rect)
      } catch {
        if (shownRef.current !== next.requestId) return
        void unanswered(next)
        forget(next.requestId)
        shownRef.current = null
        void reconsider()
        return
      }
      if (shownRef.current === next.requestId) void emit(SHOW_EVENT, next)
    }
    reconsiderRef.current = () => void reconsider()

    const finish = (requestId: number) => {
      const wasShown = shownRef.current === requestId
      forget(requestId)
      if (!wasShown) return
      shownRef.current = null
      window.setTimeout(() => {
        if (shownRef.current !== null) return
        void overlay
          .hide()
          .catch(() => undefined)
          .then(() => window.setTimeout(() => void reconsider(), 60))
      }, EXIT_MS)
    }

    void listen<PageDialogRequest>(REQUEST_EVENT, (e) => {
      if (e.payload.window !== own) return
      if (!queueRef.current.some((r) => r.requestId === e.payload.requestId)) {
        queueRef.current.push(e.payload)
      }
      const id = e.payload.closing ? tabOf(e.payload.tab) : null
      if (id) {
        holdTabClose(id)
        if (e.payload.bring && !paneOf(e.payload)) void bringForward(id)
      }
      void reconsider()
    }).then(keep)

    void listen<RevealRequest>(REVEAL_EVENT, (e) => {
      const id = e.payload.window === own ? tabOf(e.payload.tab) : null
      const waiting = queueRef.current.find((r) => r.tab === e.payload.tab && r.kind === 'leave')
      if (!id || !waiting || paneOf(waiting)) return
      queueRef.current = queueRef.current.map((r) => (r === waiting ? { ...r, closing: true } : r))
      if (e.payload.bring) void bringForward(id)
      void reconsider()
    }).then(keep)

    void listen<PageDialogSignal>(READY_EVENT, (e) => {
      const shown = queueRef.current.find((r) => r.requestId === shownRef.current)
      if (e.payload.window === own && shown) void emit(SHOW_EVENT, shown)
    }).then(keep)

    void listen<PageDialogSignal>(SIZE_EVENT, (e) => {
      const { window: from, requestId, height } = e.payload
      if (from !== own || height === undefined) return
      heights.set(requestId, height)
      if (shownRef.current === requestId) void reconsider()
    }).then(keep)

    void listen<PageDialogSignal>(CLOSE_EVENT, (e) => {
      if (e.payload.window === own) finish(e.payload.requestId)
    }).then(keep)

    void listen<number>(DISMISS_EVENT, (e) => finish(e.payload)).then(keep)

    const stopWatching = watchLayout(hostRef.current, () => void reconsider())

    return () => {
      cancelled = true
      reconsiderRef.current = () => undefined
      unlistens.forEach((fn) => fn())
      stopWatching()
      for (const req of queueRef.current) {
        void unanswered(req)
      }
      queueRef.current = []
      heights.clear()
      if (shownRef.current !== null) void overlay.hide().catch(() => undefined)
      shownRef.current = null
    }
  }, [overlay, hostRef, qc])

  useEffect(() => {
    reconsiderRef.current()
  }, [paneKey])
}
