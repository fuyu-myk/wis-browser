import { useEffect, useRef, useState, type FocusEvent, type MouseEvent } from 'react'

import type { BrowserState, Tab, UserSettings } from '@/bindings/types'
import { cx } from '@/lib/cx'
import { sidebarMode } from '@/lib/sidebarMode'
import { AssistantIcon, CanvasIcon, HistoryIcon, SettingsIcon, UsageIcon } from '@/lib/icons'

import { BookmarksButton } from '@/features/bookmarks/components/BookmarksButton'
import { Brand } from '@/components/Brand'
import { DownloadsButton } from '@/features/downloads/DownloadsButton'
import { PinnedTabs } from '@/features/tabs/components/PinnedTabs'
import { TabList } from '@/features/tabs/components/TabList'
import { TabListHead } from '@/features/tabs/components/TabListHead'
import { VpnToggle } from '@/features/network/VpnToggle'
import { WidgetDock } from '@/features/widgets/WidgetDock'
import { UpdateNotice } from '@/features/updates/components/UpdateNotice'
import { WorkspacePicker } from '@/features/workspaces/components/WorkspacePicker'
import { containerOf, isPrivate, sharingWith } from '@/features/workspaces/lib/containers'

interface SidebarProps {
  state: BrowserState
  settings: UserSettings
  /** Lifted to <Window> so the URL bar can also request expansion. */
  expanded: boolean
  setExpanded: (v: boolean) => void
  onOpenHistory: () => void
  onOpenCanvases: () => void
  onOpenSettings: () => void
  /** False until a provider key is stored, which hides the assistant entirely. */
  aiAvailable: boolean
  aiOpen: boolean
  onToggleAi: () => void
  usageOpen: boolean
  onToggleUsage: () => void
}

// Expands on edge hover, empty-area click, or URL bar activation when
// `sidebar_collapsible` is on. In focus mode it takes no room until revealed,
// which keyboard focus entering it also does.
export function Sidebar({
  state,
  settings,
  expanded,
  setExpanded,
  onOpenHistory,
  onOpenCanvases,
  onOpenSettings,
  aiAvailable,
  aiOpen,
  onToggleAi,
  usageOpen,
  onToggleUsage,
}: SidebarProps) {
  const activeWorkspace = state.workspaces.find((w) => w.id === state.active_workspace_id)
  const tabs: Tab[] = activeWorkspace
    ? activeWorkspace.tab_order
        .map((id) => state.tabs.find((t) => t.id === id))
        .filter((t): t is Tab => t !== undefined)
    : []
  const activeTab = tabs.find((t) => t.id === activeWorkspace?.active_tab_id) ?? null

  const mode = sidebarMode(settings)
  const collapsible = mode !== 'fixed'

  const asideRef = useRef<HTMLElement>(null)

  const [workspacePopoverOpen, setWorkspacePopoverOpen] = useState(false)
  const [tabMenuOpen, setTabMenuOpen] = useState(false)
  const [folderEditing, setFolderEditing] = useState(false)
  const keepOpen = workspacePopoverOpen || tabMenuOpen || folderEditing
  // A live menu/popover/edit keeps the sidebar pinned open. Tracked via a ref so
  // the window-blur handler reads the current value without re-subscribing.
  const keepOpenRef = useRef(false)
  keepOpenRef.current = keepOpen
  useEffect(() => {
    if (keepOpen) setExpanded(true)
  }, [keepOpen, setExpanded])

  useEffect(() => {
    setExpanded(false)
  }, [mode, setExpanded])

  // Broadcast collapse so open folder edit popovers discard and close.
  useEffect(() => {
    if (!expanded) window.dispatchEvent(new CustomEvent('wis-sidebar-collapsed'))
  }, [expanded])

  useEffect(() => {
    const active = document.activeElement
    if (mode === 'hidden' && !expanded && active instanceof HTMLElement && asideRef.current?.contains(active)) {
      active.blur()
    }
  }, [mode, expanded])

  const sidebarSide: 'left' | 'right' =
    settings.layout === 'sidebar_right' ? 'right' : 'left'
  useEffect(() => {
    if (!collapsible || expanded) return
    const EDGE_PX = 8
    const onMove = (e: globalThis.MouseEvent) => {
      const atEdge =
        sidebarSide === 'left'
          ? e.clientX <= EDGE_PX
          : e.clientX >= window.innerWidth - EDGE_PX
      if (atEdge) setExpanded(true)
    }
    document.addEventListener('mousemove', onMove)
    return () => document.removeEventListener('mousemove', onMove)
  }, [collapsible, expanded, sidebarSide, setExpanded])

  useEffect(() => {
    if (!collapsible || !expanded) return
    // Esc and explicit click-out close the workspace popover and
    // collapse the sidebar in a single gesture.
    const collapse = () => {
      window.dispatchEvent(new CustomEvent('wis-close-workspace-popover'))
      setWorkspacePopoverOpen(false)
      setExpanded(false)
    }
    const onPointerDown = (e: PointerEvent) => {
      const aside = asideRef.current
      if (!aside) return
      const target = e.target as Element | null
      if (aside.contains(target)) return
      if (target?.closest?.('.kb-ws-pop')) return
      if (target?.closest?.('.kb-split-menu')) return
      collapse()
    }
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault()
        collapse()
      }
    }
    const onBlur = () => {
      if (keepOpenRef.current) return
      collapse()
    }
    document.addEventListener('pointerdown', onPointerDown)
    document.addEventListener('keydown', onKeyDown)
    window.addEventListener('blur', onBlur)
    return () => {
      document.removeEventListener('pointerdown', onPointerDown)
      document.removeEventListener('keydown', onKeyDown)
      window.removeEventListener('blur', onBlur)
    }
  }, [collapsible, expanded, setExpanded])

  const handleAsideBlur = (e: FocusEvent<HTMLElement>) => {
    const next = e.relatedTarget
    if (mode !== 'hidden' || keepOpenRef.current || !next) return
    if (!e.currentTarget.contains(next)) setExpanded(false)
  }

  const handleAsideClick = (e: MouseEvent<HTMLElement>) => {
    if (!collapsible || expanded) return
    if (e.target === e.currentTarget) {
      setExpanded(true)
    }
  }

  return (
    <aside
      ref={asideRef}
      aria-label="Tabs and workspaces"
      className={cx('kb-side', { 'is-expanded': expanded })}
      onMouseLeave={() => collapsible && !keepOpen && setExpanded(false)}
      onClick={handleAsideClick}
      onFocus={() => mode === 'hidden' && setExpanded(true)}
      onBlur={handleAsideBlur}
    >
      {collapsible && (
        <div
          className="kb-side-edge"
          aria-hidden
          onMouseEnter={() => setExpanded(true)}
        />
      )}
      <Brand />
      <WorkspacePicker state={state} onOpenChange={setWorkspacePopoverOpen} />
      {activeWorkspace && (
        <PinnedTabs
          variant="sidebar"
          workspaceId={activeWorkspace.id}
          tabs={tabs}
          pinnedTabIds={activeWorkspace.pinned_tab_ids}
          activeTabId={activeTab?.id ?? null}
          onExpand={() => setExpanded(true)}
          onMenuOpenChange={setTabMenuOpen}
        />
      )}
      <TabListHead
        workspaceId={activeWorkspace?.id ?? null}
        folderCount={activeWorkspace?.tab_folders.length ?? 0}
      />
      <TabList
        workspaceId={activeWorkspace?.id ?? ('' as never)}
        tabs={tabs}
        activeTabId={activeTab?.id ?? null}
        pinnedTabIds={activeWorkspace?.pinned_tab_ids ?? []}
        folders={activeWorkspace?.tab_folders ?? []}
        selectedFolderId={activeWorkspace?.selected_folder_id ?? null}
        onSplitMenuOpenChange={setTabMenuOpen}
        onFolderEditingChange={setFolderEditing}
        workspaceOrder={state.workspaces.map((w) => w.id)}
      />
      <WidgetDock widgets={settings.sidebar_widgets} variant="sidebar" />
      {!settings.focus_mode && <UpdateNotice placement="side" />}
      <div className="kb-side-footer">
        <DownloadsButton />
        {!isPrivate(state, state.active_workspace_id) && <BookmarksButton />}
        <VpnToggle
          workspace={activeWorkspace ?? null}
          container={containerOf(state, activeWorkspace?.id) ?? null}
          sharing={sharingWith(state, activeWorkspace?.id)}
        />
        {aiAvailable && (
          <button
            type="button"
            className={cx('kb-circle-btn', { 'is-active': aiOpen })}
            aria-label="Assistant"
            aria-pressed={aiOpen}
            title="Assistant"
            onClick={onToggleAi}
          >
            <AssistantIcon />
          </button>
        )}
        <button
          type="button"
          className={cx('kb-circle-btn', { 'is-active': usageOpen })}
          aria-label="Usage"
          aria-pressed={usageOpen}
          title="Usage"
          onClick={onToggleUsage}
        >
          <UsageIcon />
        </button>
        <button
          type="button"
          className="kb-circle-btn"
          aria-label="Canvases"
          title="Canvases"
          onClick={onOpenCanvases}
        >
          <CanvasIcon />
        </button>
        <button
          type="button"
          className="kb-circle-btn"
          aria-label="History"
          title="History"
          onClick={onOpenHistory}
        >
          <HistoryIcon />
        </button>
        <button
          type="button"
          className="kb-circle-btn"
          aria-label="Settings"
          title="Settings"
          onClick={onOpenSettings}
        >
          <SettingsIcon />
        </button>
      </div>
    </aside>
  )
}
