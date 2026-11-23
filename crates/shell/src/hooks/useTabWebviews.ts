import { useCallback, useEffect, useMemo, useRef } from 'react'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { Webview } from '@tauri-apps/api/webview'
import { Window, getCurrentWindow } from '@tauri-apps/api/window'

import { commands } from '@/bindings/commands'
import type { Tab, TabId, WorkspaceId } from '@/bindings/types'
import { isChromeUrl } from '@/lib/url'
import { canParkOffscreen, currentPlatform } from '@/lib/platform'
import { sleepVerdict, type HiddenTab } from '@/lib/tabSleep'
import type { VideoPopoutController } from '@/features/video-popout/useVideoPopout'
import { switchedAwayFrom } from '@/features/video-popout/videoPopout'

const PARK_HIDDEN_OFFSCREEN = currentPlatform() === 'windows'

/** Native tab-surface corner radius at the Round setting; the Corners design
 *  control scales it through the same `--radius-scale` the chrome CSS uses
 *  (Soft 0.55, Sharp 0, Linux pinned 0). */
const WEBVIEW_CORNER_RADIUS = 12

export function currentWebviewRadius(): number {
  const scale = Number.parseFloat(
    getComputedStyle(document.body).getPropertyValue('--radius-scale'),
  )
  return Number.isFinite(scale) ? WEBVIEW_CORNER_RADIUS * scale : WEBVIEW_CORNER_RADIUS
}

const LABEL_PREFIX = 'tab-'
const PENDING = Symbol('pending-webview')
const OFFSCREEN_BOUNDS: Bounds = { x: 100000, y: 100000, width: 800, height: 600 }
const PLACEHOLDER_BOUNDS: Bounds = OFFSCREEN_BOUNDS

const EXTENSIONS_CHANGED_EVENT = 'wis-extensions-changed'
const REBUILD_TABS_EVENT = 'wis-rebuild-tabs'
/** Another window took a tab's webview over. */
const TAB_ADOPTED_EVENT = 'wis-tab-adopted'

interface TabAdopted {
  tab: TabId
  window: string
}

// How often the idle sweep checks for background webviews to discard.
const SWEEP_INTERVAL_MS = 60_000

// Most recently slept tabs whose serialized session (WKWebView
// interactionState: history, scroll, forms) is kept for restore-on-wake.
// Each blob can be tens of KB, so the cache is bounded; evicted tabs just
// cold-load like before.
const MAX_SLEEP_STATES = 30

export interface Bounds {
  x: number
  y: number
  width: number
  height: number
}

/**
 * The set of webview tabs that should be visible right now, each mapped to the
 * pane rect it should fill. Tabs not present are hidden. In single-pane mode
 * this has one entry (the active tab); in split mode one per visible pane leaf.
 */
export type WebviewLayout = Map<TabId, Bounds>

interface UseTabWebviewsArgs {
  /** Non-chrome tabs of the active workspace; the pool a visible tab is drawn from. */
  createTabs: Tab[]
  activeWorkspaceId: WorkspaceId | null
  /**
   * Every tab across all workspaces. A webview is only destroyed by close when
   * its tab disappears from this set (a real close). Background webviews may
   * still be discarded by the idle sweep and recreated on next focus.
   */
  allTabs: Tab[]
  /** The active tab; never discarded by the sleep sweep. */
  activeTabId: TabId | null
  /** When true, background webviews idle past `sleepMinutes` are discarded. */
  sleepEnabled: boolean
  sleepMinutes: number
  /**
   * Tabs in collapsed folders: discarded immediately (not after the idle delay)
   * while sleeping is enabled, since a collapsed folder is explicitly tucked away.
   */
  forceSleepTabIds?: Set<TabId>
  /** Reports the current set of discarded ("asleep") tab ids when it changes. */
  onDiscardedChange?: (discarded: Set<TabId>) => void
  /**
   * Tabs audibly playing right now: never discarded by any sleep path.
   * They sleep normally once the sound stops.
   */
  audibleTabIds?: ReadonlySet<TabId>
  /**
   * Tabs doing work: never discarded by any sleep path, and their idle delay
   * starts again once they finish.
   */
  busyTabIds?: ReadonlySet<TabId>
  /**
   * Video-popout orchestration: a hidden tab playing video floats as the
   * native mini player instead of just hiding, and folds back inline when
   * it rejoins the layout. A popped-out tab is natively visible, so it is
   * exempt from hiding and from every sleep path.
   */
  popout?: VideoPopoutController
}

interface UseTabWebviewsReturn {
  /**
   * Reconcile native webview visibility/position to `layout` and move native
   * focus to `focusedTabId`. Called directly from the host's measurement effects.
   * Webviews for newly-visible tabs are created lazily here. `transient`
   * marks a momentary hide-all (divider drag, pane animation) that must not
   * trigger popout adoption.
   */
  syncLayout: (layout: WebviewLayout, focusedTabId: TabId | null, transient?: boolean) => void
}

function labelFor(tabId: TabId): string {
  return `${LABEL_PREFIX}${tabId}`
}

async function createWebviewFor(
  window: Window,
  tab: Tab,
  workspaceId: WorkspaceId,
  rect: Bounds | null,
  restoreState: string | null,
): Promise<Webview> {
  const label = labelFor(tab.id)
  const width = rect?.width ?? PLACEHOLDER_BOUNDS.width
  const height = rect?.height ?? PLACEHOLDER_BOUNDS.height
  const park = canParkOffscreen()
  await commands.createTabWebview({
    windowLabel: window.label,
    label,
    url: tab.url,
    workspaceId,
    tabId: tab.id,
    x: park ? PLACEHOLDER_BOUNDS.x : (rect?.x ?? 0),
    y: park ? PLACEHOLDER_BOUNDS.y : (rect?.y ?? 0),
    width,
    height,
    restoreState,
  })

  const wv = await Webview.getByLabel(label)
  if (!wv) {
    throw new Error(`webview ${label} created but not retrievable`)
  }
  return wv
}

export function useTabWebviews({
  createTabs,
  activeWorkspaceId,
  allTabs,
  activeTabId,
  sleepEnabled,
  sleepMinutes,
  forceSleepTabIds,
  onDiscardedChange,
  audibleTabIds,
  busyTabIds,
  popout,
}: UseTabWebviewsArgs): UseTabWebviewsReturn {
  const webviewsRef = useRef<Map<TabId, Webview>>(new Map())
  const windowRef = useRef<Window | null>(null)
  const visibilityRef = useRef<Map<TabId, boolean>>(new Map())
  // Latest desired layout + focus.
  const layoutRef = useRef<WebviewLayout>(new Map())
  const focusedRef = useRef<TabId | null>(null)
  const lastFocusAppliedRef = useRef<TabId | null>(null)
  // When each currently-hidden webview last went hidden (for the sleep sweep).
  const hiddenSinceRef = useRef<Map<TabId, number>>(new Map())
  // Tabs whose webview has been discarded ("asleep").
  const discardedRef = useRef<Set<TabId>>(new Set())
  // Serialized sessions of slept tabs, consumed by the next wake.
  const sleepStatesRef = useRef<Map<TabId, string>>(new Map())

  // Mirror props into refs so the lazily-invoked callbacks stay current without
  // re-subscribing the measurement effects.
  const createTabsRef = useRef(createTabs)
  createTabsRef.current = createTabs
  const allTabsRef = useRef(allTabs)
  allTabsRef.current = allTabs
  const activeWorkspaceIdRef = useRef(activeWorkspaceId)
  activeWorkspaceIdRef.current = activeWorkspaceId
  const activeTabIdRef = useRef(activeTabId)
  activeTabIdRef.current = activeTabId
  const sleepEnabledRef = useRef(sleepEnabled)
  sleepEnabledRef.current = sleepEnabled
  const sleepMinutesRef = useRef(sleepMinutes)
  sleepMinutesRef.current = sleepMinutes
  const forceSleepRef = useRef<Set<TabId>>(forceSleepTabIds ?? new Set())
  forceSleepRef.current = forceSleepTabIds ?? new Set()
  const onDiscardedRef = useRef(onDiscardedChange)
  onDiscardedRef.current = onDiscardedChange
  const audibleRef = useRef<ReadonlySet<TabId>>(audibleTabIds ?? new Set())
  audibleRef.current = audibleTabIds ?? new Set()
  const busyRef = useRef<ReadonlySet<TabId>>(busyTabIds ?? new Set())
  busyRef.current = busyTabIds ?? new Set()
  const popoutRef = useRef(popout)
  popoutRef.current = popout
  const working = useCallback((id: TabId) => audibleRef.current.has(id) || busyRef.current.has(id), [])
  const hiddenTab = useCallback(
    (id: TabId): HiddenTab => ({
      spared: (popoutRef.current?.isPopout(id) ?? false) || audibleRef.current.has(id),
      busy: busyRef.current.has(id),
      forced: forceSleepRef.current.has(id),
      since: hiddenSinceRef.current.get(id) ?? null,
    }),
    [],
  )
  // True while the current layout is a momentary hide-all.
  const transientRef = useRef(false)
  // The workspace each tab was last shown in.
  const shownInRef = useRef(new Map<TabId, WorkspaceId>())

  if (windowRef.current === null) {
    windowRef.current = getCurrentWindow()
  }

  // Recompute the "asleep" set: every non-chrome tab that has no live webview
  // (never loaded yet after a restart, or discarded by the sweep). Notifies the
  // consumer only when the set actually changes.
  const recomputeDiscarded = useCallback(() => {
    const map = webviewsRef.current
    const next = new Set<TabId>()
    for (const t of allTabsRef.current) {
      if (isChromeUrl(t.url)) continue
      const wv = map.get(t.id)
      const loaded = wv != null && (wv as unknown) !== PENDING
      if (!loaded) next.add(t.id)
    }
    const prev = discardedRef.current
    let changed = next.size !== prev.size
    if (!changed) {
      for (const id of next) {
        if (!prev.has(id)) {
          changed = true
          break
        }
      }
    }
    if (changed) {
      discardedRef.current = next
      onDiscardedRef.current?.(new Set(next))
    }
  }, [])

  // Discard a background webview, first capturing its serialized session so
  // the next wake restores history/scroll/forms instead of cold-loading.
  // Set once `ensureWebview` exists; lets the sleep teardown revive a tab
  // that rejoined the layout while its old webview was still closing.
  const ensureWebviewRef = useRef<((id: TabId) => void) | null>(null)
  const creatingRef = useRef(new Set<TabId>())
  // Taken over by another window while this one was still creating it.
  const handedOverRef = useRef(new Set<TabId>())
  // Asked to rebuild while still being created, which may have read the old
  // settings: rebuilt as soon as the webview exists, unless it is then audible
  // or busy and the ask spares those.
  const rebuildWhenCreatedRef = useRef(new Map<TabId, boolean>())
  // Asked to rebuild while popped out: rebuilt once it folds back in.
  const rebuildAfterPopoutRef = useRef(new Set<TabId>())

  const sleepWebview = useCallback(
    (id: TabId, wv: Webview) => {
      // Hold the slot with pending until the native close completes.
      webviewsRef.current.set(id, PENDING as unknown as Webview)
      void commands.stashTabPreview(id).catch(() => undefined)
      void commands
        .tabInteractionState(id)
        .then((state) => {
          if (!state) return
          const cache = sleepStatesRef.current
          cache.delete(id)
          cache.set(id, state)
          while (cache.size > MAX_SLEEP_STATES) {
            const oldest = cache.keys().next().value
            if (oldest === undefined) break
            cache.delete(oldest)
          }
          // Persist to disk so a slept-then-quit tab restores its scrolled
          // position + history on next launch.
          void commands.persistTabSession(id, state).catch(() => undefined)
        })
        .catch(() => undefined)
        .finally(() => {
          void commands
            .closeTabWebview(wv.label)
            .catch((err: unknown) => {
              // eslint-disable-next-line no-console
              console.error(`sleep close ${id}`, err)
            })
            .finally(() => {
              if ((webviewsRef.current.get(id) as unknown) === PENDING) {
                webviewsRef.current.delete(id)
              }
              recomputeDiscarded()
              if (layoutRef.current.has(id)) ensureWebviewRef.current?.(id)
            })
        })
    },
    [recomputeDiscarded],
  )

  // Rebuild the listed tabs through the sleep path, so they keep their session
  // and come back under the new extensions or workspace hardening. Extensions
  // spare audible, busy and popped-out tabs; hardening folds a popped-out tab back
  // and rebuilds it then.
  useEffect(() => {
    let cancelled = false
    const unlistens: UnlistenFn[] = []
    const keep = (fn: UnlistenFn) => (cancelled ? fn() : unlistens.push(fn))
    const rebuild = (ids: TabId[], spareAudible: boolean) => {
      for (const id of ids) {
        const wv = webviewsRef.current.get(id)
        if (creatingRef.current.has(id)) rebuildWhenCreatedRef.current.set(id, spareAudible)
        if (!wv || (wv as unknown) === PENDING) continue
        if (popoutRef.current?.isPopout(id)) {
          if (!spareAudible) {
            rebuildAfterPopoutRef.current.add(id)
            popoutRef.current.release(id)
          }
          continue
        }
        if (spareAudible && working(id)) continue
        sleepWebview(id, wv)
      }
    }
    void listen<TabId[]>(EXTENSIONS_CHANGED_EVENT, (event) => rebuild(event.payload, true)).then(keep)
    void listen<TabId[]>(REBUILD_TABS_EVENT, (event) => rebuild(event.payload, false)).then(keep)
    return () => {
      cancelled = true
      unlistens.forEach((fn) => fn())
    }
  }, [sleepWebview, working])

  // Another window shows a tab whose webview this one held.
  useEffect(() => {
    let cancelled = false
    let unlisten: UnlistenFn | null = null
    void listen<TabAdopted>(TAB_ADOPTED_EVENT, ({ payload }) => {
      if (payload.window === windowRef.current?.label) return
      const id = payload.tab
      if (creatingRef.current.has(id)) handedOverRef.current.add(id)
      webviewsRef.current.delete(id)
      visibilityRef.current.delete(id)
      shownInRef.current.delete(id)
      hiddenSinceRef.current.delete(id)
      sleepStatesRef.current.delete(id)
      rebuildWhenCreatedRef.current.delete(id)
      rebuildAfterPopoutRef.current.delete(id)
      recomputeDiscarded()
    }).then((fn) => {
      if (cancelled) fn()
      else unlisten = fn
    })
    return () => {
      cancelled = true
      unlisten?.()
    }
  }, [recomputeDiscarded])

  // Reconcile a single webview's visibility/position against the desired layout.
  const reconcileOne = useCallback((id: TabId, wv: Webview) => {
    const rect = layoutRef.current.get(id)
    const vis = visibilityRef.current
    if (rect) {
      const shownIn = activeWorkspaceIdRef.current
      if (shownIn) shownInRef.current.set(id, shownIn)
      if (popoutRef.current?.isPopout(id)) {
        popoutRef.current.onVisible(id)
        return
      }
      hiddenSinceRef.current.delete(id)
      if (vis.get(id) !== true) {
        vis.set(id, true)
        showWithBounds(wv, rect)
      } else {
        applyBounds(wv, rect)
      }
    } else {
      // The popout owns this webview's visibility and bounds while it floats.
      if (popoutRef.current?.isPopout(id)) return
      if (!hiddenSinceRef.current.has(id)) {
        hiddenSinceRef.current.set(id, Date.now())
      }
      if (vis.get(id) !== false) {
        vis.set(id, false)
        // Refresh the hover preview at switch-away.
        void commands.stashTabPreview(id).catch(() => undefined)
        void commands.setTabWebviewShown(wv.label, false).catch(() => undefined)
        if (PARK_HIDDEN_OFFSCREEN) applyBounds(wv, OFFSCREEN_BOUNDS)
        const belongsTo = allTabsRef.current.find((t) => t.id === id)?.workspace_id
        if (
          !transientRef.current &&
          id !== activeTabIdRef.current &&
          switchedAwayFrom(shownInRef.current.get(id), belongsTo)
        ) {
          popoutRef.current?.onHidden(id)
        }
      }
    }
  }, [])

  // Create the webview for a tab that has become visible but has none yet.
  const ensureWebview = useCallback(
    (tabId: TabId) => {
      const map = webviewsRef.current
      const window = windowRef.current
      const wsId = activeWorkspaceIdRef.current
      if (!window || !wsId || map.has(tabId)) return
      const tab = createTabsRef.current.find((t) => t.id === tabId)
      if (!tab) return

      map.set(tabId, PENDING as unknown as Webview)
      creatingRef.current.add(tabId)
      const rect = layoutRef.current.get(tabId) ?? null
      const restoreState = sleepStatesRef.current.get(tabId) ?? null
      sleepStatesRef.current.delete(tabId)

      void createWebviewFor(window, tab, wsId, rect, restoreState).then(
        (wv) => {
          creatingRef.current.delete(tabId)
          const spare = rebuildWhenCreatedRef.current.get(tabId)
          const rebuild = rebuildWhenCreatedRef.current.delete(tabId) && !(spare && working(tabId))
          if (handedOverRef.current.delete(tabId)) return
          const stillLive = allTabsRef.current.some(
            (t) => t.id === tabId && !isChromeUrl(t.url),
          )
          if (!stillLive) {
            map.delete(tabId)
            void commands.closeTabWebview(wv.label).catch(() => undefined)
            return
          }
          map.set(tabId, wv)
          if (rebuild) {
            sleepWebview(tabId, wv)
            return
          }
          recomputeDiscarded()
          void commands
            .setWebviewCornerRadius(labelFor(tabId), currentWebviewRadius())
            .catch(() => undefined)
          reconcileOne(tabId, wv)
          if (tabId === focusedRef.current) {
            void wv.setFocus().catch(() => undefined)
            lastFocusAppliedRef.current = tabId
          }
        },
        (err: unknown) => {
          creatingRef.current.delete(tabId)
          rebuildWhenCreatedRef.current.delete(tabId)
          if (handedOverRef.current.delete(tabId)) return
          map.delete(tabId)
          // eslint-disable-next-line no-console
          console.error(`create webview ${tabId}`, err)
        },
      )
    },
    [reconcileOne, recomputeDiscarded, sleepWebview, working],
  )
  ensureWebviewRef.current = ensureWebview

  // The Corners design setting scales the native tab surface radius too;
  // re-apply to every live webview when it changes.
  useEffect(() => {
    const apply = () => {
      const radius = currentWebviewRadius()
      for (const [id, wv] of webviewsRef.current.entries()) {
        if ((wv as unknown) === PENDING) continue
        void commands.setWebviewCornerRadius(labelFor(id), radius).catch(() => undefined)
      }
    }
    const mo = new MutationObserver(apply)
    mo.observe(document.body, { attributes: true, attributeFilter: ['data-corners'] })
    return () => mo.disconnect()
  }, [])

  // Close any leftover webviews from a previous run on first mount.
  useEffect(() => {
    let cancelled = false
    void Webview.getAll().then(async (all) => {
      if (cancelled) return
      const myWindow = windowRef.current?.label
      const liveLabels = new Set(
        Array.from(webviewsRef.current.keys()).map((id) => labelFor(id)),
      )
      for (const wv of all) {
        if (!wv.label.startsWith(LABEL_PREFIX)) continue
        if (wv.window.label !== myWindow) continue
        if (liveLabels.has(wv.label)) continue
        await commands.closeTabWebview(wv.label).catch(() => undefined)
      }
    })
    return () => {
      cancelled = true
    }
  }, [])

  // Destroy webviews whose tab was actually closed (gone from every workspace).
  // Also refreshes the "asleep" set so newly-added tabs dim until first shown
  // and closed tabs drop out of it.
  useEffect(() => {
    if (!activeWorkspaceId) return
    const map = webviewsRef.current
    const liveIds = new Set(allTabs.filter((t) => !isChromeUrl(t.url)).map((t) => t.id))

    for (const [id, wv] of Array.from(map.entries())) {
      if (liveIds.has(id)) continue
      // A popped-out tab folds back natively before its webview dies.
      popoutRef.current?.noteClosed(id)
      if ((wv as unknown) !== PENDING) {
        void commands.closeTabWebview(labelFor(id)).catch((err: unknown) => {
          // eslint-disable-next-line no-console
          console.error(`close webview ${id}`, err)
        })
      }
      map.delete(id)
      visibilityRef.current.delete(id)
      shownInRef.current.delete(id)
      hiddenSinceRef.current.delete(id)
      sleepStatesRef.current.delete(id)
    }
    recomputeDiscarded()
  }, [allTabs, activeWorkspaceId, recomputeDiscarded])

  // Idle sweep: discard background webviews hidden past the threshold.
  useEffect(() => {
    let lastTick = Date.now()
    const interval = setInterval(() => {
      const now = Date.now()
      // Time the system slept is not time hidden.
      const gap = now - lastTick - SWEEP_INTERVAL_MS
      lastTick = now
      if (gap > SWEEP_INTERVAL_MS) {
        for (const [id, since] of hiddenSinceRef.current) {
          hiddenSinceRef.current.set(id, since + gap)
        }
      }
      if (!sleepEnabledRef.current) return
      const map = webviewsRef.current
      const thresholdMs = Math.max(1, sleepMinutesRef.current) * 60_000
      let changed = false
      for (const [id, wv] of Array.from(map.entries())) {
        if ((wv as unknown) === PENDING) continue
        if (layoutRef.current.has(id)) continue // visible
        if (id === activeTabIdRef.current) continue
        const verdict = sleepVerdict(hiddenTab(id), now, thresholdMs)
        if (verdict === 'start') hiddenSinceRef.current.set(id, now)
        if (verdict !== 'sleep') continue
        sleepWebview(id, wv)
        visibilityRef.current.delete(id)
        hiddenSinceRef.current.delete(id)
        changed = true
      }
      if (changed) recomputeDiscarded()
    }, SWEEP_INTERVAL_MS)
    return () => clearInterval(interval)
  }, [hiddenTab, recomputeDiscarded, sleepWebview])

  // Discard collapsed-folder tabs the moment they're collapsed, rather than
  // waiting for the next sweep. The key collapses the set to a stable string so
  // this only fires when membership actually changes. Audibility and work
  // changes also re-run it: a playing or busy tab is exempt while it sounds or
  // works, and must be reaped as soon as it goes silent (pause, mute, media
  // end) or finishes, not a sweep-tick later.
  // So does the active tab: collapsing the folder the current tab sits in
  // leaves it exempt below, and it must be reaped the moment the user moves
  // away.
  const forceSleepKey = useMemo(
    () => Array.from(forceSleepTabIds ?? []).sort().join(','),
    [forceSleepTabIds],
  )
  const audibleKey = useMemo(
    () => Array.from(audibleTabIds ?? []).sort().join(','),
    [audibleTabIds],
  )
  const busyKey = useMemo(() => Array.from(busyTabIds ?? []).sort().join(','), [busyTabIds])
  useEffect(() => {
    if (!sleepEnabledRef.current) return
    const map = webviewsRef.current
    let changed = false
    for (const id of forceSleepRef.current) {
      if (id === activeTabIdRef.current) continue
      if (layoutRef.current.has(id)) continue
      if (sleepVerdict(hiddenTab(id), 0, 0) !== 'sleep') continue
      const wv = map.get(id)
      if (wv == null || (wv as unknown) === PENDING) continue
      sleepWebview(id, wv)
      visibilityRef.current.delete(id)
      hiddenSinceRef.current.delete(id)
      changed = true
    }
    if (changed) recomputeDiscarded()
  }, [forceSleepKey, audibleKey, busyKey, activeTabId, hiddenTab, recomputeDiscarded, sleepWebview])

  // After a popout restore lands, the webview is hidden in the main window.
  useEffect(() => {
    popout?.setReconcile((id: TabId) => {
      const rebuild = rebuildAfterPopoutRef.current.delete(id)
      const wv = webviewsRef.current.get(id)
      if (!wv || (wv as unknown) === PENDING) return
      if (rebuild) {
        sleepWebview(id, wv)
        return
      }
      hiddenSinceRef.current.delete(id)
      visibilityRef.current.set(id, false)
      reconcileOne(id, wv)
    })
  }, [popout, reconcileOne, sleepWebview])

  const syncLayout = useCallback(
    (layout: WebviewLayout, focusedTabId: TabId | null, transient = false) => {
      layoutRef.current = layout
      focusedRef.current = focusedTabId
      transientRef.current = transient
      // Lazily create webviews for tabs that just became visible.
      for (const id of layout.keys()) {
        if (!webviewsRef.current.has(id)) ensureWebview(id)
      }
      for (const [id, wv] of webviewsRef.current) {
        if ((wv as unknown) === PENDING) continue
        reconcileOne(id, wv)
      }
      if (focusedTabId && focusedTabId !== lastFocusAppliedRef.current) {
        const wv = webviewsRef.current.get(focusedTabId)
        if (wv && (wv as unknown) !== PENDING) {
          void wv.setFocus().catch(() => undefined)
          lastFocusAppliedRef.current = focusedTabId
        }
      }
    },
    [reconcileOne, ensureWebview],
  )

  return { syncLayout }
}

/**
 * Reveal a (possibly previously-hidden) webview and size it to `bounds`.
 */
function showWithBounds(wv: Webview, bounds: Bounds): void {
  applyBounds(wv, bounds)
  void commands
    .setTabWebviewShown(wv.label, true)
    .then(() => applyBounds(wv, bounds))
    .catch(() => undefined)
}

function applyBounds(wv: Webview, bounds: Bounds): void {
  void commands
    .setTabWebviewBounds(wv.label, bounds.x, bounds.y, bounds.width, bounds.height)
    .catch(() => undefined)
}

