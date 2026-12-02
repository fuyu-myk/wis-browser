import { useCallback, useEffect, useRef, useState } from 'react'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { useQueryClient } from '@tanstack/react-query'

import type { BrowserState, Tab, TabId, UserSettings } from '@/bindings/types'
import { cx } from '@/lib/cx'
import { sidebarMode } from '@/lib/sidebarMode'
import { showToast } from '@/lib/toast'
import { HISTORY_URL, SETTINGS_URL, USAGE_URL } from '@/lib/url'
import { BROWSER_STATE_KEY } from '@/hooks/useBrowserState'
import { openCanvases } from '@/features/canvas/hooks/openCanvases'
import { useBookmarksOverlay } from '@/features/bookmarks/hooks/useBookmarksOverlay'
import { useClearDataOverlay } from '@/features/privacy/hooks/useClearDataOverlay'
import { useDownloadsOverlay } from '@/features/downloads/useDownloadsOverlay'
import { useCommandPaletteOverlay } from '@/features/keyboard/useCommandPaletteOverlay'
import { useDockIcon } from '@/hooks/useDockIcon'
import { useWindowPickerOverlay } from '@/features/workspaces/hooks/useWindowPickerOverlay'
import { useExternalUrls } from '@/hooks/useExternalUrls'
import { useNavGuardOverlay } from '@/features/page-prompts/useNavGuardOverlay'
import { useOpenInTab } from '@/hooks/useOpenInTab'
import { usePageMenu } from '@/features/page-tools/usePageMenu'
import { usePeekOverlay } from '@/features/page-tools/usePeekOverlay'
import { useTabHoverPreview } from '@/features/tabs/hooks/useTabHoverPreview'
import { useScreenshotToastOverlay } from '@/features/screenshot/useScreenshotToastOverlay'
import { useScreenshotRegionOverlay } from '@/features/screenshot/useScreenshotRegionOverlay'
import { useToastOverlay } from '@/hooks/useToastOverlay'
import { useConfirmOverlay } from '@/hooks/useConfirmOverlay'
import { useKeyActions } from '@/features/keyboard/useKeyActions'
import { useKeybindCapture } from '@/hooks/useKeybindCapture'
import { useNavigateOrCreateTab } from '@/hooks/useNavigateOrCreateTab'
import { useSwipeAccentSync } from '@/hooks/useSwipeAccentSync'
import { useAiAvailable } from '@/features/ai/hooks/useAiAvailable'
import { useAiAsk } from '@/features/ai/hooks/useAiAsk'
import { useWorkspaceBackground } from '@/features/workspaces/hooks/useWorkspaceBackground'

import { Content } from '@/components/Content'
import { DiscardedTabsContext } from '@/features/tabs/components/DiscardedTabsContext'
import { NavRow } from '@/components/NavRow'
import { Sidebar } from '@/components/Sidebar'
import { TopBar } from '@/components/TopBar'
import { TopTabsRail } from '@/components/TopTabsRail'
import { FloatingUrlBar } from '@/features/urlbar/UrlBar'
import { prefetchWidgetFavicons } from '@/features/widgets/WidgetFavicon'
import { WindowControls } from '@/components/WindowControls'
import { UpdateNotice } from '@/features/updates/components/UpdateNotice'
import { isPrivate } from '@/features/workspaces/lib/containers'

interface WindowProps {
  state: BrowserState
  settings: UserSettings
}

export function Window({ state, settings }: WindowProps) {
  const [sidebarExpanded, setSidebarExpanded] = useState(false)
  const [aiOpen, setAiOpen] = useState(false)
  const [usageOpen, setUsageOpen] = useState(false)
  const [discardedTabs, setDiscardedTabs] = useState<ReadonlySet<TabId>>(new Set())
  const onDiscardedChange = useCallback(
    (next: Set<TabId>) => setDiscardedTabs(next),
    [],
  )
  useKeyActions()
  useKeybindCapture(settings.keybindings, { takeFocusOnMount: true })
  useCommandPaletteOverlay()
  useWindowPickerOverlay()
  useClearDataOverlay()
  usePeekOverlay()
  useTabHoverPreview()
  useOpenInTab()
  usePageMenu()
  useExternalUrls()
  useNavGuardOverlay()
  useBookmarksOverlay()
  useDownloadsOverlay()
  useScreenshotToastOverlay()
  useScreenshotRegionOverlay()
  useToastOverlay()
  useConfirmOverlay()

  const layoutClass = `layout-${settings.layout.replace('_', '-')}`
  const isSidebar = settings.layout !== 'top_tabs'
  const mode = sidebarMode(settings)
  const collapsible = isSidebar && mode !== 'fixed'
  const glassOn = settings.glass_enabled
  const showWindowTopUrl = isSidebar
  const railSide = settings.top_tabs_rail_side
  const railClass = !isSidebar ? `has-rail rail-${railSide}` : ''

  const activeWorkspace = state.workspaces.find((w) => w.id === state.active_workspace_id)
  const activeTab: Tab | null =
    activeWorkspace?.active_tab_id != null
      ? state.tabs.find((t) => t.id === activeWorkspace.active_tab_id) ?? null
      : null

  useWorkspaceBackground(activeWorkspace ?? null)

  const qc = useQueryClient()
  const navigateOrCreate = useNavigateOrCreateTab(activeWorkspace?.id ?? null, activeTab)
  const openSettings = () => navigateOrCreate(SETTINGS_URL)
  const openHistory = () => navigateOrCreate(HISTORY_URL)
  const openCanvasesTab = () => {
    if (!activeWorkspace) return
    void openCanvases(activeWorkspace.id, state.tabs, activeTab?.id ?? null)
      .then(() => qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }))
      .catch(() => showToast('Canvases could not be opened.'))
  }
  const openUsagePage = () => {
    navigateOrCreate(USAGE_URL)
    setUsageOpen(false)
  }

  useDockIcon(isPrivate(state, state.active_workspace_id))
  useSwipeAccentSync(settings)

  const aiAvailable = useAiAvailable(settings.ai)
  const aiAsk = useAiAsk()
  useEffect(() => {
    if (!aiAvailable) setAiOpen(false)
  }, [aiAvailable])

  const openedAskRef = useRef(0)
  useEffect(() => {
    if (!aiAsk || aiAsk.seq <= openedAskRef.current) return
    openedAskRef.current = aiAsk.seq
    if (aiAvailable) setAiOpen(true)
  }, [aiAsk, aiAvailable])

  // Warm the favicon cache for sidebar widgets on startup (and when the set
  // changes).
  const widgetUrlsKey = settings.sidebar_widgets.map((w) => w.url).join('\n')
  useEffect(() => {
    const timer = window.setTimeout(() => {
      prefetchWidgetFavicons(widgetUrlsKey ? widgetUrlsKey.split('\n') : [])
    }, 4000)
    return () => window.clearTimeout(timer)
  }, [widgetUrlsKey])

  return (
    <DiscardedTabsContext.Provider value={discardedTabs}>
    <div
      className={cx('kb-window', layoutClass, railClass, {
        collapsible,
        'focus-mode': mode === 'hidden',
        'glass-on': glassOn,
        'has-window-top-url': showWindowTopUrl,
        'has-window-top': isSidebar,
      })}
    >
      {isSidebar && (
        <div className="kb-window-top" data-tauri-drag-region>
          <NavRow activeTab={activeTab} circular />
          <div className="kb-urlpill-wrap">
            <FloatingUrlBar
              activeTab={activeTab}
              fallbackWorkspaceId={activeWorkspace?.id ?? null}
              inline
            />
          </div>
          {mode === 'hidden' && <UpdateNotice placement="top" />}
          <WindowControls />
        </div>
      )}

      {settings.layout === 'top_tabs' ? (
        <>
          <TopBar state={state} onOpenSettings={openSettings} />
          <TopTabsRail
            state={state}
            side={railSide}
            onOpenSettings={openSettings}
            onOpenHistory={openHistory}
            onOpenCanvases={openCanvasesTab}
            aiAvailable={aiAvailable}
            aiOpen={aiOpen}
            onToggleAi={() => setAiOpen((v) => !v)}
            usageOpen={usageOpen}
            onToggleUsage={() => setUsageOpen((v) => !v)}
          />
        </>
      ) : (
        <Sidebar
          state={state}
          settings={settings}
          expanded={sidebarExpanded}
          setExpanded={setSidebarExpanded}
          onOpenHistory={openHistory}
          onOpenCanvases={openCanvasesTab}
          onOpenSettings={openSettings}
          aiAvailable={aiAvailable}
          aiOpen={aiOpen}
          onToggleAi={() => setAiOpen((v) => !v)}
          usageOpen={usageOpen}
          onToggleUsage={() => setUsageOpen((v) => !v)}
        />
      )}
      <Content
        state={state}
        aiOpen={aiOpen}
        aiAsk={aiAsk}
        onCloseAi={() => setAiOpen(false)}
        usageOpen={usageOpen}
        onCloseUsage={() => setUsageOpen(false)}
        onOpenUsagePage={openUsagePage}
        onOpenSettings={openSettings}
        onDiscardedChange={onDiscardedChange}
      />
      <WindowResizeEdges />
    </div>
    </DiscardedTabsContext.Provider>
  )
}

// Thin resize handles around the window perimeter.
const RESIZE_EDGES = [
  'North',
  'South',
  'East',
  'West',
  'NorthEast',
  'NorthWest',
  'SouthEast',
  'SouthWest',
] as const

const EDGE_CLASS: Record<(typeof RESIZE_EDGES)[number], string> = {
  North: 'n',
  South: 's',
  East: 'e',
  West: 'w',
  NorthEast: 'ne',
  NorthWest: 'nw',
  SouthEast: 'se',
  SouthWest: 'sw',
}

function WindowResizeEdges() {
  return (
    <>
      {RESIZE_EDGES.map((dir) => (
        <div
          key={dir}
          className={`kb-resize kb-resize-${EDGE_CLASS[dir]}`}
          onPointerDown={(e) => {
            if (e.button !== 0) return
            void getCurrentWindow().startResizeDragging(dir).catch(() => undefined)
          }}
        />
      ))}
    </>
  )
}
