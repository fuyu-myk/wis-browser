import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
} from 'react'
import { createPortal } from 'react-dom'
import { useQueryClient } from '@tanstack/react-query'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

import { commands } from '@/bindings/commands'
import type { BrowserState, Workspace } from '@/bindings/types'
import { cx } from '@/lib/cx'
import { errorMessage } from '@/lib/errors'
import { showToast } from '@/lib/toast'
import { nextAccent } from '@/lib/accents'
import { moveFocusByArrow } from '@/lib/arrowNav'
import { scrollBehavior } from '@/lib/motion'
import { ChevronLeftIcon, ChevronRightIcon, PencilIcon, PlusIcon } from '@/lib/icons'
import { SlidingMark } from '@/components/SlidingMark'
import { WisMark } from '@/components/WisMark'
import { BROWSER_STATE_KEY } from '@/hooks/useBrowserState'
import { useExclusiveMenu } from '@/hooks/useMenuGate'
import { renderIconRef } from '@/features/workspaces/lib/iconGlyphs'
import { isPrivate, linkableContainers } from '@/features/workspaces/lib/containers'
import { pageStep, revealDelta, stripEdges } from '@/features/workspaces/lib/strip'
import { usePendingRename } from '@/features/workspaces/hooks/usePendingRename'
import { useSidebarPlacement } from '@/features/workspaces/hooks/useSidebarPlacement'
import { WorkspacePopover } from '@/features/workspaces/components/WorkspacePopover'

interface WorkspacePickerProps {
  state: BrowserState
  /** Notified whenever a picker menu opens or closes. */
  onOpenChange?: (open: boolean) => void
}

type Menu = 'edit' | 'add' | null

const EDIT_WIDTH = 210
const ADD_WIDTH = 190
/** One icon plus the gap after it, when the strip has fewer than two. */
const FALLBACK_STEP = 30
/** The strip's edge fade (`--strip-fade`); an icon under it counts as hidden. */
const STRIP_FADE = 12
const PANE_FOCUS_EVENT = 'wis-pane-focus'

/**
 * The workspace picker: an edit button, then every workspace's icon on a
 * strip that scrolls between two arrows, the current one marked by the shared
 * sliding highlight.
 */
export function WorkspacePicker({ state, onOpenChange }: WorkspacePickerProps) {
  const qc = useQueryClient()
  const [menu, setMenu] = useState<Menu>(null)
  const [popEl, setPopEl] = useState<HTMLDivElement | null>(null)
  const frameRef = useRef<HTMLDivElement | null>(null)
  const editRef = useRef<HTMLButtonElement | null>(null)
  const addRef = useRef<HTMLButtonElement | null>(null)
  const menuRef = useRef<Menu>(null)
  menuRef.current = menu
  const stripRef = useRef<HTMLDivElement | null>(null)
  const creating = useRef(false)
  const [edges, setEdges] = useState({ atStart: true, atEnd: true })
  const { pendingRenameWorkspaceId, requestRename, clearRename } = usePendingRename()

  const activeId = state.active_workspace_id
  const activePrivate = isPrivate(state, activeId)
  const order = state.workspaces.map((w) => w.id).join(',')

  const edit = useSidebarPlacement(menu === 'edit', frameRef, EDIT_WIDTH)
  const add = useSidebarPlacement(menu === 'add', addRef, ADD_WIDTH)

  useEffect(() => {
    onOpenChange?.(menu !== null)
  }, [menu, onOpenChange])

  useExclusiveMenu(menu !== null, () => setMenu(null))

  useEffect(() => {
    if (pendingRenameWorkspaceId) setMenu('edit')
  }, [pendingRenameWorkspaceId])

  const editWasOpen = useRef(false)
  useEffect(() => {
    if (editWasOpen.current && menu !== 'edit' && pendingRenameWorkspaceId) clearRename()
    editWasOpen.current = menu === 'edit'
  }, [menu, pendingRenameWorkspaceId, clearRename])

  useEffect(() => {
    if (menu === null) return
    void commands.focusSelf().catch(() => undefined)
    const anchor = menu === 'edit' ? frameRef.current : addRef.current
    const onDown = (e: MouseEvent) => {
      const t = e.target as Node | null
      if (!t || popEl?.contains(t) || anchor?.contains(t)) return
      setMenu(null)
    }
    document.addEventListener('mousedown', onDown)
    let unlisten: UnlistenFn | null = null
    let cancelled = false
    void listen(PANE_FOCUS_EVENT, () => setMenu(null)).then((fn) => {
      if (cancelled) fn()
      else unlisten = fn
    })
    return () => {
      cancelled = true
      unlisten?.()
      document.removeEventListener('mousedown', onDown)
    }
  }, [menu, popEl])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || menuRef.current === null) return
      const anchor = menuRef.current === 'edit' ? editRef.current : addRef.current
      setMenu(null)
      anchor?.focus()
    }
    const onCloseRequest = () => setMenu(null)
    document.addEventListener('keydown', onKey)
    window.addEventListener('wis-close-workspace-popover', onCloseRequest)
    return () => {
      document.removeEventListener('keydown', onKey)
      window.removeEventListener('wis-close-workspace-popover', onCloseRequest)
    }
  }, [])

  const syncEdges = useCallback(() => {
    const strip = stripRef.current
    if (!strip) return
    const next = stripEdges(strip.scrollLeft, strip.scrollWidth, strip.clientWidth)
    setEdges((prev) =>
      prev.atStart === next.atStart && prev.atEnd === next.atEnd ? prev : next,
    )
  }, [])

  const reveal = useCallback((behavior: ScrollBehavior) => {
    const strip = stripRef.current
    const item = strip?.querySelector<HTMLElement>('.kb-ws-item.is-active')
    if (!strip || !item) return
    const start = strip.scrollLeft
    const delta = revealDelta(
      start,
      start + strip.clientWidth,
      item.offsetLeft,
      item.offsetLeft + item.offsetWidth,
      STRIP_FADE,
    )
    if (delta !== 0) strip.scrollBy({ left: delta, behavior })
  }, [])

  const firstReveal = useRef(true)
  useLayoutEffect(() => {
    reveal(firstReveal.current ? 'auto' : scrollBehavior())
    firstReveal.current = false
    syncEdges()
  }, [activeId, order, reveal, syncEdges])

  useEffect(() => {
    const strip = stripRef.current
    if (!strip) return
    const ro = new ResizeObserver(() => {
      reveal('auto')
      syncEdges()
    })
    ro.observe(strip)
    return () => ro.disconnect()
  }, [reveal, syncEdges])

  const scrollPage = (direction: -1 | 1) => {
    const strip = stripRef.current
    if (!strip || (direction < 0 ? edges.atStart : edges.atEnd)) return
    const items = strip.querySelectorAll<HTMLElement>('.kb-ws-item')
    const step =
      items.length > 1 ? items[1].offsetLeft - items[0].offsetLeft : FALLBACK_STEP
    const left = direction * pageStep(strip.clientWidth - STRIP_FADE, step)
    strip.scrollBy({ left, behavior: scrollBehavior() })
  }

  const pick = (ws: Workspace) => {
    if (ws.id === activeId) {
      setMenu((m) => (m === 'edit' ? null : 'edit'))
      return
    }
    setMenu(null)
    void commands
      .setActiveWorkspace(ws.id)
      .then(() => qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }))
      .catch((err: unknown) => showToast(errorMessage(err)))
  }

  const create = async (privateWorkspace: boolean) => {
    setMenu(null)
    if (creating.current) return
    creating.current = true
    try {
      const ws = privateWorkspace
        ? await commands.createPrivateWorkspace('Private', 'ink')
        : await commands.createWorkspace(
            'New workspace',
            nextAccent(state.workspaces.map((w) => w.accent)),
          )
      await commands.setActiveWorkspace(ws.id)
      await qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY })
      requestRename(ws.id)
    } catch (err) {
      showToast(errorMessage(err))
    } finally {
      creating.current = false
    }
  }

  const privateIds = new Set(
    state.workspaces.filter((w) => isPrivate(state, w.id)).map((w) => w.id),
  )

  return (
    <div className="kb-ws-picker-row">
      <div
        ref={frameRef}
        className={cx('kb-ws-picker', { 'is-private': activePrivate })}
        role="toolbar"
        aria-label="Workspaces"
        onKeyDown={(e) => moveFocusByArrow(e, e.currentTarget, 'button', 'horizontal')}
      >
        <button
          ref={editRef}
          type="button"
          className="kb-ws-picker-edit"
          aria-label="Edit workspaces"
          title="Edit workspaces"
          aria-haspopup="dialog"
          aria-expanded={menu === 'edit'}
          onClick={() => setMenu((m) => (m === 'edit' ? null : 'edit'))}
        >
          <PencilIcon />
        </button>
        <button
          type="button"
          className="kb-ws-picker-arrow"
          aria-label="Earlier workspaces"
          aria-disabled={edges.atStart}
          tabIndex={-1}
          onClick={() => scrollPage(-1)}
        >
          <ChevronLeftIcon />
        </button>
        <div
          ref={stripRef}
          className={cx('kb-ws-strip', {
            'fade-start': !edges.atStart,
            'fade-end': !edges.atEnd,
          })}
          onScroll={syncEdges}
        >
          <SlidingMark
            strip={stripRef}
            selector={`.kb-ws-item[data-ws="${CSS.escape(activeId)}"]`}
            layoutKey={order}
          />
          {state.workspaces.map((ws) => (
            <button
              key={ws.id}
              type="button"
              data-ws={ws.id}
              className={cx('kb-ws-item', { 'is-active': ws.id === activeId })}
              aria-label={ws.name}
              aria-current={ws.id === activeId ? 'true' : undefined}
              tabIndex={ws.id === activeId ? undefined : -1}
              title={ws.name}
              onClick={() => pick(ws)}
            >
              <WorkspaceMark ws={ws} privateWorkspace={privateIds.has(ws.id)} />
            </button>
          ))}
        </div>
        <button
          type="button"
          className="kb-ws-picker-arrow"
          aria-label="Later workspaces"
          aria-disabled={edges.atEnd}
          tabIndex={-1}
          onClick={() => scrollPage(1)}
        >
          <ChevronRightIcon />
        </button>
      </div>
      <button
        ref={addRef}
        type="button"
        className="kb-circle-btn kb-ws-picker-add"
        aria-label="New workspace"
        title="New workspace"
        aria-haspopup="menu"
        aria-expanded={menu === 'add'}
        onClick={() => setMenu((m) => (m === 'add' ? null : 'add'))}
      >
        <PlusIcon />
      </button>
      {menu === 'edit' &&
        createPortal(
          <WorkspacePopover
            popRef={setPopEl}
            style={{ ...edit.style, visibility: edit.placed ? 'visible' : 'hidden' }}
            placed={edit.placed}
            workspaces={state.workspaces}
            privateIds={privateIds}
            containers={linkableContainers(state)}
            palette={state.settings.custom_accent_palette}
            activeId={activeId}
            onPick={() => setMenu(null)}
            initialEditingId={pendingRenameWorkspaceId}
            onEditingFinished={clearRename}
          />,
          document.body,
        )}
      {menu === 'add' &&
        createPortal(
          <AddMenu
            popRef={setPopEl}
            style={{ ...add.style, visibility: add.placed ? 'visible' : 'hidden' }}
            placed={add.placed}
            onCreate={(privateWorkspace) => void create(privateWorkspace)}
          />,
          document.body,
        )}
    </div>
  )
}

interface WorkspaceMarkProps {
  ws: Workspace
  privateWorkspace: boolean
}

function WorkspaceMark({ ws, privateWorkspace }: WorkspaceMarkProps) {
  if (privateWorkspace) {
    return (
      <span className="kb-ws-private-badge" aria-hidden="true">
        <WisMark variant="solid-closed" size={16} />
      </span>
    )
  }
  const custom = ws.custom_accent
  return (
    <span
      className={cx('kb-ws-dot', `accent-${ws.accent}`, { 'has-icon': !!ws.icon })}
      style={custom ? (ws.icon ? { color: custom } : { background: custom }) : undefined}
      aria-hidden="true"
    >
      {renderIconRef(ws.icon, 14)}
    </span>
  )
}

interface AddMenuProps {
  popRef: (el: HTMLDivElement | null) => void
  style: CSSProperties
  placed: boolean
  onCreate: (privateWorkspace: boolean) => void
}

function AddMenu({ popRef, style, placed, onCreate }: AddMenuProps) {
  const ref = useRef<HTMLDivElement | null>(null)
  useEffect(() => {
    if (placed) ref.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus()
  }, [placed])
  return (
    <div
      ref={(el) => {
        ref.current = el
        popRef(el)
      }}
      className={cx('kb-ws-pop', 'kb-ws-addmenu', { 'is-in': placed })}
      role="menu"
      aria-label="New workspace"
      style={style}
      onKeyDown={(e) => moveFocusByArrow(e, e.currentTarget, '[role="menuitem"]')}
    >
      <button type="button" role="menuitem" onClick={() => onCreate(false)}>
        <PlusIcon />
        <span>New workspace</span>
      </button>
      <button type="button" role="menuitem" onClick={() => onCreate(true)}>
        <WisMark variant="solid-closed" size={15} />
        <span>New private workspace</span>
      </button>
    </div>
  )
}
