import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type FormEvent,
  type KeyboardEvent,
  type MouseEvent,
  type RefObject,
} from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'

import { commands } from '@/bindings/commands'
import { ExtensionsButton } from '@/features/extensions/components/ExtensionsButton'
import { SiteButton } from '@/features/site/components/SiteButton'
import { TranslateButton } from '@/features/translation/TranslateButton'
import { ZoomIndicator } from '@/features/zoom/ZoomIndicator'
import type { Tab, TabId, WorkspaceId } from '@/bindings/types'
import { LoadProgressBar } from '@/features/urlbar/LoadProgressBar'
import { cx } from '@/lib/cx'
import { activeEngine, isChromeUrl, resolveInput } from '@/lib/url'
import { bookmarkFoldersKey, bookmarksKey } from '@/features/bookmarks/lib/bookmarkKeys'
import { useBookmarkSync } from '@/features/bookmarks/hooks/useBookmarkSync'
import { BMPICKER_OPEN_EVENT, BOOKMARK_PAGE_EVENT, lastFolderKey, PIN_CAP } from '@/features/bookmarks/lib/bookmarkMenu'
import {
  ADDRESS_CAPTURE_EVENT,
  CAPTURE_LOGIN_EVENT,
  CARD_CAPTURE_EVENT,
  VAULTMENU_CLOSE_EVENT,
  VAULTMENU_FILL_EVENT,
  VAULTMENU_OPEN_EVENT,
  type AddressCaptureEvent,
  type CaptureEvent,
  type CardCaptureEvent,
  type VaultMenuFill,
} from '@/features/vault/lib/vaultMenu'
import { BROWSER_STATE_KEY, useBrowserState } from '@/hooks/useBrowserState'
import { FOCUS_URLBAR_EVENT } from '@/features/keyboard/useKeyActions'
import { SIGNUP_FIELD_EVENT } from '@/features/vault/hooks/useSignupOffer'
import { useOpenTabActions } from '@/features/urlbar/useOpenTabActions'
import { useOverlay } from '@/hooks/useOverlay'
import { useUrlbarSuggest } from '@/features/urlbar/useUrlbarSuggest'
import { watchLayout } from '@/lib/layoutWatch'
import { isPrivate } from '@/features/workspaces/lib/containers'
import { emitInWindow, listenInWindow } from '@/lib/windowEvents'

/** Hide the http(s):// prefix in the address bar. */
function displayUrl(url: string): string {
  return url.replace(/^https?:\/\//, '')
}

/** The http(s) host of a tab's URL, or null for chrome/blank pages. */
function hostOf(tab: Tab | null): string | null {
  if (!tab || isChromeUrl(tab.url)) return null
  try {
    const u = new URL(tab.url)
    if (u.protocol !== 'http:' && u.protocol !== 'https:') return null
    return u.host.replace(/^www\./, '')
  } catch {
    return null
  }
}

/** How long a focus request waits for a hidden address bar to appear. */
const REVEAL_WAIT_MS = 330

const VAULT_HAS_KEY = 'vault-has'
const SIGNUP_FIELD_KEY = 'signup-field'

/**
 * Key button in the address bar, shown when a login is saved for the current
 * site or a login was just captured there. It anchors the `overlay-vaultmenu`
 * dropdown (the save prompt + saved-account picker) directly beneath itself, so
 * the menu always drops below the header and never covers the tab strip. The
 * chrome owns positioning + open/close; the surface renders + reports height.
 */
function AutofillKey({ activeTab }: { activeTab: Tab | null }) {
  const host = useMemo(() => hostOf(activeTab), [activeTab])
  const qc = useQueryClient()
  const overlay = useOverlay('vaultmenu')
  const btnRef = useRef<HTMLButtonElement>(null)
  const openRef = useRef(false)
  const [autoOpen, setAutoOpen] = useState(false)
  const [pendingHost, setPendingHost] = useState<string | null>(null)
  const [addressPending, setAddressPending] = useState(false)
  const [cardPending, setCardPending] = useState(false)

  const { data: hasCreds } = useQuery({
    queryKey: [VAULT_HAS_KEY, host],
    queryFn: () => (host ? commands.vaultHasCredentials(host) : Promise.resolve(false)),
    enabled: host !== null,
    staleTime: 30_000,
  })

  // A focused password field that is not a sign-in one makes "Use a strong
  // password" available, which is the way in when signup detection misses.
  const tabId = activeTab?.id ?? null
  const tabIdRef = useRef(tabId)
  tabIdRef.current = tabId
  const { data: passwordField } = useQuery({
    queryKey: [SIGNUP_FIELD_KEY, tabId],
    queryFn: () => (tabId ? commands.signupField(tabId) : Promise.resolve(null)),
    enabled: tabId !== null,
  })

  // A pending capture keeps the prompt alive regardless of the current page host.
  const hasPending = pendingHost !== null || addressPending || cardPending
  const visible = hasPending || (host != null && hasCreds === true) || passwordField != null

  const anchorRect = useCallback(() => {
    const width = 300
    const el = btnRef.current
    if (el) {
      const r = el.getBoundingClientRect()
      return { x: Math.round(Math.max(8, r.right - width)), y: Math.round(r.bottom + 6), width }
    }
    const page = document.querySelector('.kb-content-host')?.getBoundingClientRect()
    if (!page) return null
    return { x: Math.round(Math.max(8, page.right - width - 8)), y: Math.round(page.top + 8), width }
  }, [])

  const open = useCallback(
    async (fill?: { tab: TabId; credentialId?: number }) => {
      const a = anchorRect()
      if (!a) return
      await overlay
        .show({ x: 0, y: 0, width: window.innerWidth, height: window.innerHeight })
        .catch(() => undefined)
      openRef.current = true
      await emitInWindow(VAULTMENU_OPEN_EVENT, { ...a, fill }).catch(() => undefined)
    },
    [anchorRect, overlay],
  )

  useEffect(() => {
    let un: UnlistenFn | null = null
    let cancelled = false
    void listen<VaultMenuFill>(VAULTMENU_FILL_EVENT, (e) => {
      if (e.payload.window !== getCurrentWindow().label || e.payload.tab !== tabIdRef.current) return
      void open({ tab: e.payload.tab, credentialId: e.payload.credentialId })
    }).then((fn) => (cancelled ? fn() : (un = fn)))
    return () => {
      cancelled = true
      un?.()
    }
  }, [open])

  const close = useCallback(async () => {
    if (openRef.current) {
      openRef.current = false
      await overlay.hide().catch(() => undefined)
    }
    setPendingHost(null)
    setAddressPending(false)
    setCardPending(false)
    void qc.invalidateQueries({ queryKey: [VAULT_HAS_KEY] })
  }, [overlay, qc])

  useEffect(() => {
    void commands.ensureOverlay('vaultmenu').catch(() => undefined)
  }, [])

  useEffect(() => {
    let un: UnlistenFn | null = null
    let cancelled = false
    void listen(SIGNUP_FIELD_EVENT, () => {
      void qc.invalidateQueries({ queryKey: [SIGNUP_FIELD_KEY] })
    }).then((fn) => (cancelled ? fn() : (un = fn)))
    return () => {
      cancelled = true
      un?.()
    }
  }, [qc])

  // A navigation drops the page's fields, so the answer goes stale with it.
  useEffect(() => {
    void qc.invalidateQueries({ queryKey: [SIGNUP_FIELD_KEY] })
  }, [activeTab?.url, qc])

  // Recover this tab's outstanding capture (after a post-login navigation
  // re-renders this bar, or on switching back to the tab).
  useEffect(() => {
    if (!tabId) {
      setPendingHost(null)
      setAddressPending(false)
      setCardPending(false)
      return
    }
    let cancelled = false
    void commands.capturePending(tabId).then((p) => {
      if (cancelled) return
      setPendingHost(p?.host ?? null)
      if (p && !openRef.current) setAutoOpen(true)
    })
    void commands
      .addressCapturePending(tabId)
      .then((address) => {
        if (cancelled) return
        setAddressPending(address !== null)
        if (address && !address.quiet && !openRef.current) setAutoOpen(true)
      })
      .catch(() => undefined)
    void commands
      .cardCapturePending(tabId)
      .then((card) => {
        if (cancelled) return
        setCardPending(card !== null)
        if (card && !card.quiet && !openRef.current) setAutoOpen(true)
      })
      .catch(() => undefined)
    return () => {
      cancelled = true
    }
  }, [host, tabId])

  useEffect(() => {
    let un: UnlistenFn | null = null
    let cancelled = false
    void listen<CaptureEvent>(CAPTURE_LOGIN_EVENT, (e) => {
      if (e.payload.tab !== tabIdRef.current) return
      setPendingHost(e.payload.host)
      setAutoOpen(true)
    }).then((fn) => (cancelled ? fn() : (un = fn)))
    return () => {
      cancelled = true
      un?.()
    }
  }, [])

  useEffect(() => {
    let un: UnlistenFn | null = null
    let cancelled = false
    void listen<AddressCaptureEvent>(ADDRESS_CAPTURE_EVENT, (e) => {
      if (e.payload.tab !== tabIdRef.current) return
      setAddressPending(true)
      if (!e.payload.quiet) setAutoOpen(true)
    }).then((fn) => (cancelled ? fn() : (un = fn)))
    return () => {
      cancelled = true
      un?.()
    }
  }, [])

  useEffect(() => {
    let un: UnlistenFn | null = null
    let cancelled = false
    void listen<CardCaptureEvent>(CARD_CAPTURE_EVENT, (e) => {
      if (e.payload.tab !== tabIdRef.current) return
      setCardPending(true)
      if (!e.payload.quiet) setAutoOpen(true)
    }).then((fn) => (cancelled ? fn() : (un = fn)))
    return () => {
      cancelled = true
      un?.()
    }
  }, [])

  useEffect(() => {
    if (visible && autoOpen) {
      setAutoOpen(false)
      void open()
    }
  }, [visible, autoOpen, open])

  useEffect(() => {
    let unC: UnlistenFn | null = null
    let cancelled = false
    void listenInWindow(VAULTMENU_CLOSE_EVENT, () => void close()).then((fn) =>
      cancelled ? fn() : (unC = fn),
    )
    return () => {
      cancelled = true
      unC?.()
    }
  }, [close])

  useEffect(() => {
    const onResize = () => {
      if (!openRef.current) return
      const a = anchorRect()
      if (!a) return
      void overlay
        .show({ x: 0, y: 0, width: window.innerWidth, height: window.innerHeight })
        .catch(() => undefined)
      void emitInWindow(VAULTMENU_OPEN_EVENT, a).catch(() => undefined)
    }
    return watchLayout(document.querySelector('.kb-content-host'), onResize)
  }, [anchorRect, overlay])

  useEffect(() => {
    void close()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeTab?.id])

  if (!visible) return null

  const toggle = () => {
    if (openRef.current) void close()
    else void open()
  }

  return (
    <button
      ref={btnRef}
      type="button"
      className="kb-urlbar-key"
      title="Saved logins"
      aria-label="Saved logins"
      onMouseDown={(e) => {
        e.preventDefault()
        e.stopPropagation()
      }}
      onClick={toggle}
    >
      <KeyGlyph />
    </button>
  )
}

function KeyGlyph() {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      <circle cx="7.5" cy="15.5" r="4.5" />
      <path d="M10.7 12.3 19 4" />
      <path d="m16 7 3 3" />
      <path d="m14 9 2 2" />
    </svg>
  )
}

function useUrlBarForm(
  activeTab: Tab | null,
  fallbackWorkspaceId: WorkspaceId | null,
  inputRef: RefObject<HTMLInputElement>,
) {
  const qc = useQueryClient()
  const [value, setValue] = useState(displayUrl(activeTab?.url ?? ''))

  useEffect(() => {
    setValue(displayUrl(activeTab?.url ?? ''))
  }, [activeTab?.url, activeTab?.id])

  const navigate = useMutation({
    mutationFn: ({ id, url }: { id: Tab['id']; url: string }) =>
      commands.navigateTab(id, url),
    onSuccess: () => qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }),
  })

  const create = useMutation({
    mutationFn: ({ workspaceId, url }: { workspaceId: WorkspaceId; url: string }) =>
      commands.createTab(workspaceId, url),
    onSuccess: () => qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }),
  })

  const workspaceId = activeTab?.workspace_id ?? fallbackWorkspaceId

  const { data: state } = useBrowserState()
  const searchSettings = state?.settings

  /** Navigate (or search) for a raw address-bar string, remembering searches. */
  const go = useCallback(
    (raw: string) => {
      const resolved = resolveInput(raw, searchSettings)
      if (!resolved) return
      if (resolved.isSearch && workspaceId) {
        void commands.recordSearch(raw.trim(), workspaceId).catch(() => undefined)
      }
      if (activeTab) {
        navigate.mutate({ id: activeTab.id, url: resolved.url })
      } else if (workspaceId) {
        create.mutate({ workspaceId, url: resolved.url })
      }
    },
    [activeTab, workspaceId, navigate, create, searchSettings],
  )

  const { findOpenTab, switchToTab } = useOpenTabActions()

  const engineLabelFor = useCallback(
    (query: string) =>
      resolveInput(query, searchSettings)?.engineLabel ?? activeEngine(searchSettings).label,
    [searchSettings],
  )

  const suggest = useUrlbarSuggest({
    inputRef,
    workspaceId,
    tabId: activeTab?.id ?? null,
    commit: go,
    setValue,
    switchToTab,
    findOpenTab,
    engineLabelFor,
  })

  function onSubmit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    suggest.reset()
    go(value)
  }

  function onChange(e: ChangeEvent<HTMLInputElement>) {
    suggest.onInput(e.target.value)
  }

  // Uncommitted edits never outlive the editing session.
  const revert = useCallback(() => {
    setValue(displayUrl(activeTab?.url ?? ''))
  }, [activeTab?.url])

  return { value, onChange, onSubmit, suggest, revert }
}

/**
 * Focus + select-all the URL bar input on receipt of the `wis-focus-urlbar`
 * window event (Cmd+L / Cmd+E). Mounted by each visible URL-bar variant;
 * if both are mounted simultaneously the first one wins.
 *
 * `beforeFocus` lets the sidebar variant expand its collapsed shell first
 * so the input has somewhere visible to land. The actual focus is deferred
 * to the next animation frame to give layout time to settle.
 */
function useFocusOnEvent(
  inputRef: RefObject<HTMLInputElement>,
  beforeFocus?: () => void,
) {
  useEffect(() => {
    const onFocus = (event: Event) => {
      const select = (event as CustomEvent<{ select?: boolean }>).detail?.select ?? true
      beforeFocus?.()

      const until = performance.now() + REVEAL_WAIT_MS
      const tryFocus = (now: number) => {
        const input = inputRef.current
        if (!input) return
        if (input.offsetParent === null && now < until) {
          requestAnimationFrame(tryFocus)
          return
        }
        input.focus()
        if (select) input.select()
      }
      requestAnimationFrame(tryFocus)
    }
    window.addEventListener(FOCUS_URLBAR_EVENT, onFocus as EventListener)
    return () => window.removeEventListener(FOCUS_URLBAR_EVENT, onFocus as EventListener)
  }, [inputRef, beforeFocus])
}

function useSelectAllOnChromeClick(inputRef: RefObject<HTMLInputElement>) {
  const focusedRef = useRef(false)

  useEffect(() => {
    const input = inputRef.current
    if (!input) return
    const onFocus = () => {
      focusedRef.current = true
    }
    const onBlur = () => {
      focusedRef.current = false
    }
    input.addEventListener('focus', onFocus)
    input.addEventListener('blur', onBlur)
    return () => {
      input.removeEventListener('focus', onFocus)
      input.removeEventListener('blur', onBlur)
    }
  }, [inputRef])

  return (e: MouseEvent<HTMLElement>) => {
    const input = inputRef.current
    if (!input) return
    const clickedInput = e.target === input
    if (clickedInput && focusedRef.current) return
    e.preventDefault()
    requestAnimationFrame(() => {
      input.focus()
      input.select()
    })
  }
}

/**
 * Bookmark star on the right of the address bar. Clicking bookmarks the active
 * page into the last-used folder (default: unfiled) and opens a small folder
 * picker anchored under the star to confirm/change it; the choice persists for
 * next time. Clicking again when already bookmarked removes it. Hidden for
 * chrome pages and private workspaces.
 */
function BookmarkStar({ activeTab }: { activeTab: Tab | null }) {
  const qc = useQueryClient()
  const { data: state } = useBrowserState()
  useBookmarkSync()
  const overlay = useOverlay('bmpicker')
  const btnRef = useRef<HTMLButtonElement>(null)
  const wsId = activeTab?.workspace_id ?? null
  const privateWorkspace = isPrivate(state, wsId)
  const bookmarkable =
    !!activeTab && !isChromeUrl(activeTab.url) && !privateWorkspace && wsId !== null

  useEffect(() => {
    void commands.ensureOverlay('bmpicker').catch(() => undefined)
  }, [])

  const bookmarks = useQuery({
    queryKey: wsId ? bookmarksKey(wsId) : ['bookmarks', 'none'],
    queryFn: () => commands.listBookmarks(wsId!),
    enabled: bookmarkable,
  })
  const folders = useQuery({
    queryKey: wsId ? bookmarkFoldersKey(wsId) : ['bookmark-folders', 'none'],
    queryFn: () => commands.listBookmarkFolders(wsId!),
    enabled: bookmarkable,
  })
  const existing =
    activeTab && bookmarkable
      ? (bookmarks.data?.find((b) => b.url === activeTab.url) ?? null)
      : null

  const onClick = async () => {
    if (!activeTab || !wsId) return
    if (existing) {
      await commands.deleteBookmark(existing.id).catch(() => undefined)
      void qc.invalidateQueries({ queryKey: bookmarksKey(wsId) })
      return
    }

    // New bookmarks land in the last-used folder (unfiled by default).
    let lastFolderId: number | null = null
    try {
      const raw = localStorage.getItem(lastFolderKey(wsId))
      if (raw && raw !== 'unfiled') {
        const id = Number(raw)
        if ((folders.data ?? []).some((f) => f.id === id)) lastFolderId = id
      }
    } catch {
      /* ignore */
    }

    const pinnedCount = (bookmarks.data ?? []).filter((b) => b.pinned).length
    const autoPin = pinnedCount < PIN_CAP

    const bm = await commands
      .addBookmark({
        workspaceId: wsId,
        folderId: lastFolderId,
        url: activeTab.url,
        title: activeTab.title,
        faviconHash: activeTab.favicon?.hash ?? null,
        pinned: autoPin,
      })
      .catch(() => null)
    void qc.invalidateQueries({ queryKey: bookmarksKey(wsId) })
    if (!bm) return

    // Open the folder picker anchored under the star.
    const el = btnRef.current
    if (!el) return
    const r = el.getBoundingClientRect()
    const width = 240
    await overlay
      .show({ x: 0, y: 0, width: window.innerWidth, height: window.innerHeight })
      .catch(() => undefined)
    await emitInWindow(BMPICKER_OPEN_EVENT, {
      bookmarkId: bm.id,
      workspaceId: wsId,
      currentFolderId: lastFolderId,
      x: Math.round(Math.max(8, r.right - width)),
      y: Math.round(r.bottom + 6),
      width,
    }).catch(() => undefined)
  }

  // The bookmark_page keybinding pushes this button. Re-registered per
  // render so the handler always closes over the current bookmark state.
  useEffect(() => {
    if (!bookmarkable) return
    const handler = () => void onClick()
    window.addEventListener(BOOKMARK_PAGE_EVENT, handler)
    return () => window.removeEventListener(BOOKMARK_PAGE_EVENT, handler)
  })

  if (!bookmarkable) return null

  return (
    <button
      ref={btnRef}
      type="button"
      className={cx('kb-urlbar-key', 'kb-urlbar-star', { 'is-on': !!existing })}
      title={existing ? 'Remove bookmark' : 'Bookmark this page'}
      aria-label={existing ? 'Remove bookmark' : 'Bookmark this page'}
      aria-pressed={!!existing}
      onMouseDown={(e) => {
        e.preventDefault()
        e.stopPropagation()
      }}
      onClick={() => void onClick()}
    >
      <StarGlyph filled={!!existing} />
    </button>
  )
}

function StarGlyph({ filled }: { filled: boolean }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill={filled ? 'currentColor' : 'none'}
      stroke="currentColor"
      strokeWidth={2}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      <path d="M12 17.3 6.2 20.5l1.1-6.5L2.5 9.3l6.5-.9L12 2.5l3 5.9 6.5.9-4.8 4.7 1.1 6.5z" />
    </svg>
  )
}

/**
 * Hands the current page off to the OS default browser. An exit hatch for
 * pages the embedded WebKit engine can't fully handle (e.g. Widevine video).
 * Shown for any real http(s) page; hidden on chrome pages and the launchpad.
 */
function OpenExternalButton({ activeTab }: { activeTab: Tab | null }) {
  const canOpen = hostOf(activeTab) !== null
  if (!canOpen || !activeTab) return null
  return (
    <button
      type="button"
      className="kb-urlbar-key"
      title="Open in your default browser"
      aria-label="Open in your default browser"
      onMouseDown={(e) => {
        e.preventDefault()
        e.stopPropagation()
      }}
      onClick={() => void commands.openInExternalBrowser(activeTab.url).catch(() => undefined)}
    >
      <ExternalGlyph />
    </button>
  )
}

function ExternalGlyph() {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      <path d="M15 3h6v6" />
      <path d="M10 14 21 3" />
      <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" />
    </svg>
  )
}

// ─── Floating / horizontal-pill variant ──────────────────────────────────

export interface FloatingUrlBarProps {
  activeTab: Tab | null
  fallbackWorkspaceId: WorkspaceId | null
  /**
   * When `true`, drop the absolute positioning.
   */
  inline?: boolean
}

export function FloatingUrlBar({
  activeTab,
  fallbackWorkspaceId,
  inline = false,
}: FloatingUrlBarProps) {
  const inputRef = useRef<HTMLInputElement | null>(null)
  const form = useUrlBarForm(activeTab, fallbackWorkspaceId, inputRef)
  const handleMouseDown = useSelectAllOnChromeClick(inputRef)
  useFocusOnEvent(inputRef)
  // First Esc closes the dropdown (handled by the suggest hook); a second
  // discards the edit and blurs.
  const handleKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (form.suggest.onKeyDown(e)) return
    if (e.key === 'Escape') {
      form.revert()
      e.currentTarget.blur()
    }
  }
  const handleBlur = () => {
    form.suggest.onBlur()
    form.revert()
  }
  return (
    <form
      className={cx('kb-urlpill-inline', { inline })}
      aria-label="Address bar"
      onMouseDown={handleMouseDown}
      onSubmit={form.onSubmit}
    >
      <SiteButton activeTab={activeTab} />
      <input
        ref={inputRef}
        className="kb-urlbar-input"
        type="text"
        value={form.value}
        onChange={form.onChange}
        onFocus={form.suggest.onFocus}
        onBlur={handleBlur}
        onKeyDown={handleKeyDown}
        placeholder="Enter search or web address"
        aria-label="Search or web address"
        role="combobox"
        aria-autocomplete="list"
        aria-expanded={form.suggest.expanded}
        spellCheck={false}
      />
      <span className="kb-sr-only" aria-live="polite">
        {form.suggest.spoken}
      </span>
      <ZoomIndicator activeTab={activeTab} />
      <TranslateButton activeTab={activeTab} />
      <AutofillKey activeTab={activeTab} />
      <OpenExternalButton activeTab={activeTab} />
      <ExtensionsButton
        workspaceId={activeTab?.workspace_id ?? fallbackWorkspaceId}
        activeTabId={activeTab?.id ?? null}
      />
      <BookmarkStar activeTab={activeTab} />
      <LoadProgressBar activeTab={activeTab} />
    </form>
  )
}
