import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'

import type { TabId } from '@/bindings/types'
import { cx } from '@/lib/cx'
import { useBrowserState, useUpdateSettings } from '@/hooks/useBrowserState'
import { useScrollMemory } from '@/hooks/useScrollMemory'
import { DownloadIcon, GlobeIcon, LockIcon, MonitorIcon, PanelTopIcon, PlusIcon, SearchIcon, SunIcon } from '@/lib/icons'
import {
  BookmarkIcon,
  CardIcon,
  BoxIcon,
  DatabaseIcon,
  GridIcon,
  ImportIcon,
  InfoIcon,
  KeyboardIcon,
  KeyIcon,
  MapPinIcon,
  PaletteIcon,
  PuzzleIcon,
  ShieldIcon,
  SparkleIcon,
  VaultIcon,
  WifiIcon,
} from '@/components/settingsIcons'
import { BookmarksSection } from '@/features/bookmarks/components/BookmarksSection'
import { ImportSection } from '@/features/data-import/ImportSection'
import { ExtensionsSection } from '@/features/extensions/components/ExtensionsSection'
import { SearchSection } from '@/features/settings/components/SearchSection'
import { AppearanceSection } from '@/features/settings/components/AppearanceSection'
import { DesignSection } from '@/features/settings/components/DesignSection'
import { LayoutSection } from '@/features/settings/components/LayoutSection'
import { NewTabSection } from '@/features/new-tab/NewTabSection'
import { SidebarWidgetsSection } from '@/features/widgets/SidebarWidgetsSection'
import { PerformanceSection } from '@/features/settings/components/PerformanceSection'
import { DownloadsSection } from '@/features/downloads/DownloadsSection'
import { PrivacySection } from '@/features/privacy/components/PrivacySection'
import { NetworkSection } from '@/features/network/NetworkSection'
import { CompatibilitySection } from '@/features/site/components/CompatibilitySection'
import { SiteDataSection } from '@/features/privacy/components/SiteDataSection'
import { VaultSection } from '@/features/vault/components/VaultSection'
import { PasswordsSection } from '@/features/vault/components/PasswordsSection'
import { useVaultStatus } from '@/features/vault/hooks/useVaultStatus'
import { navTarget } from '@/features/vault/lib/vaultSections'
import { AddressesSection } from '@/features/vault/components/AddressesSection'
import { CardsSection } from '@/features/vault/components/CardsSection'
import { KeyboardShortcutsSection } from '@/features/keyboard/KeyboardShortcutsSection'
import { BackupSection } from '@/features/settings/components/BackupSection'
import { AboutSection } from '@/features/updates/components/AboutSection'
import { AiSection } from '@/features/ai/components/AiSection'
import { SettingsSearch } from '@/features/settings/components/SettingsSearch'
import { scrollBehavior } from '@/lib/motion'
import { firstStop } from '@/lib/tabFocus'
import { usePinnedTitle } from '@/features/settings/hooks/usePinnedTitle'
import { containerOf, isPrivate, sharingWith } from '@/features/workspaces/lib/containers'
import { ContainersSection } from '@/features/containers/ContainersSection'

interface NavSection {
  id: string
  label: string
  icon: React.ReactNode
}

const NAV_SECTIONS: ReadonlyArray<NavSection> = [
  { id: 'appearance', label: 'Appearance', icon: <SunIcon /> },
  { id: 'design', label: 'Design', icon: <PaletteIcon /> },
  { id: 'layout', label: 'Layout', icon: <PanelTopIcon /> },
  { id: 'search', label: 'Search', icon: <SearchIcon /> },
  { id: 'newtab', label: 'New tab', icon: <PlusIcon /> },
  { id: 'widgets', label: 'Sidebar widgets', icon: <GridIcon /> },
  { id: 'performance', label: 'Performance', icon: <MonitorIcon /> },
  { id: 'downloads', label: 'Downloads', icon: <DownloadIcon /> },
  { id: 'privacy', label: 'Privacy', icon: <ShieldIcon /> },
  { id: 'containers', label: 'Containers', icon: <BoxIcon /> },
  { id: 'network', label: 'Network', icon: <WifiIcon /> },
  { id: 'compatibility', label: 'Compatibility', icon: <GlobeIcon /> },
  { id: 'sitedata', label: 'Site data', icon: <DatabaseIcon /> },
  { id: 'bookmarks', label: 'Bookmarks', icon: <BookmarkIcon /> },
  { id: 'import', label: 'Import', icon: <ImportIcon /> },
  { id: 'extensions', label: 'Extensions', icon: <PuzzleIcon /> },
  { id: 'vault', label: 'Vault', icon: <VaultIcon /> },
  { id: 'passwords', label: 'Passwords', icon: <KeyIcon /> },
  { id: 'addresses', label: 'Addresses', icon: <MapPinIcon /> },
  { id: 'cards', label: 'Payment cards', icon: <CardIcon /> },
  { id: 'ai', label: 'AI assistant', icon: <SparkleIcon /> },
  { id: 'shortcuts', label: 'Shortcuts', icon: <KeyboardIcon /> },
  { id: 'backup', label: 'Backup & restore', icon: <LockIcon /> },
  { id: 'about', label: 'About', icon: <InfoIcon /> },
]

function focusHeading(section: Element | null | undefined): void {
  const heading = section?.querySelector<HTMLElement>('.sec-h')
  if (!heading) return
  heading.tabIndex = -1
  heading.focus({ preventScroll: true })
}

export function SettingsPage({ tabId }: { tabId: TabId }) {
  const { data: state } = useBrowserState()
  const update = useUpdateSettings()
  const activeWorkspace = state?.workspaces.find((w) => w.id === state.active_workspace_id)
  const activePrivate = isPrivate(state, state?.active_workspace_id)
  const activeContainer = containerOf(state, activeWorkspace?.id)
  const activeSharing = sharingWith(state, activeWorkspace?.id)
  const vaultOpen = useVaultStatus().data?.unlocked ?? false

  const mainRef = useRef<HTMLDivElement | null>(null)
  const attachScroll = useScrollMemory(tabId)
  const setMain = useCallback(
    (el: HTMLDivElement | null) => {
      mainRef.current = el
      attachScroll(el)
    },
    [attachScroll],
  )
  const mainEl = useCallback(() => mainRef.current, [])
  const pinned = usePinnedTitle(mainRef, state !== undefined)
  const [query, setQuery] = useState('')
  const searching = query !== ''
  const [activeSection, setActiveSection] = useState<string>(NAV_SECTIONS[0].id)
  // Non-null while a click-initiated smooth scroll is in flight.
  const scrollLockRef = useRef<number | null>(null)
  const navRef = useRef<HTMLElement | null>(null)
  const [navInd, setNavInd] = useState<{
    top: number
    height: number
    left: number
    width: number
  } | null>(null)
  useLayoutEffect(() => {
    const btn = navRef.current?.querySelector<HTMLElement>('button.is-active')
    if (!btn) {
      setNavInd(null)
      return
    }
    setNavInd({
      top: btn.offsetTop,
      height: btn.offsetHeight,
      left: btn.offsetLeft,
      width: btn.offsetWidth,
    })
  }, [activeSection, searching])

  // Highlight the section currently dominating the viewport.
  useEffect(() => {
    const root = mainRef.current
    if (!root) return
    const observed = NAV_SECTIONS.map((s) => root.querySelector<HTMLElement>(`#${s.id}`)).filter(
      (el): el is HTMLElement => el !== null,
    )
    if (observed.length === 0) return
    const obs = new IntersectionObserver(
      (entries) => {
        if (scrollLockRef.current !== null) return
        const visible = entries
          .filter((e) => e.isIntersecting)
          .sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top)
        if (visible.length > 0 && visible[0].target.id) {
          setActiveSection(visible[0].target.id)
        }
      },
      { root, threshold: 0, rootMargin: '0px 0px -70% 0px' },
    )
    for (const el of observed) obs.observe(el)
    return () => obs.disconnect()
  }, [vaultOpen])

  if (!state) return null
  const settings = state.settings
  const navOnRight =
    settings.layout === 'sidebar_right' ||
    (settings.layout === 'top_tabs' && settings.top_tabs_rail_side === 'right')

  // Optimistic: the indicator moves before the smooth scroll lands.
  const showSection = (id: string) => {
    setActiveSection(id)
    if (scrollLockRef.current !== null) window.clearTimeout(scrollLockRef.current)
    scrollLockRef.current = window.setTimeout(() => {
      scrollLockRef.current = null
    }, 700)
  }

  const scrollTo = (picked: string, fromKeyboard = false) => {
    const id = navTarget(picked, vaultOpen)
    showSection(id)
    const el = mainRef.current?.querySelector(`#${id}`)
    if (el) el.scrollIntoView({ behavior: scrollBehavior(), block: 'start' })
    if (fromKeyboard) focusHeading(el)
  }

  const reveal = (row: HTMLElement) => {
    const section = row.closest<HTMLElement>('.sec')?.id
    if (section) showSection(section)
    row.scrollIntoView({ behavior: scrollBehavior(), block: 'center' })
    row.classList.remove('is-found')
    void row.offsetWidth
    row.classList.add('is-found')
    row.addEventListener('animationend', () => row.classList.remove('is-found'), { once: true })
    const control = firstStop(row)
    if (control) control.focus({ preventScroll: true })
    else focusHeading(row.closest('.sec'))
  }

  return (
    <div
      className={cx('kb-settings-page', { 'nav-right': navOnRight })}
      aria-label="Settings"
      onFocus={(e) => {
        const t = e.target
        if (t instanceof HTMLInputElement && (t.type === 'number' || t.type === 'text')) {
          t.select()
          t.dataset.selectAll = '1'
        }
      }}
      onMouseUp={(e) => {
        const t = e.target
        if (t instanceof HTMLInputElement && t.dataset.selectAll === '1') {
          delete t.dataset.selectAll
          e.preventDefault()
        }
      }}
    >
      <nav className="kb-settings-nav" aria-label="Settings sections" ref={navRef}>
        <h1 className="kb-settings-nav-title">Settings</h1>
        <SettingsSearch query={query} onQuery={setQuery} root={mainEl} onPick={reveal} />
        {!searching && navInd !== null && (
          <span
            className="kb-settings-nav-ind"
            style={{
              top: navInd.top,
              height: navInd.height,
              left: navInd.left,
              width: navInd.width,
            }}
            aria-hidden
          />
        )}
        {!searching &&
          NAV_SECTIONS.map((s) => (
            <button
              key={s.id}
              type="button"
              className={cx({ 'is-active': activeSection === s.id })}
              aria-current={activeSection === s.id ? 'true' : undefined}
              onClick={(e) => scrollTo(s.id, e.detail === 0)}
            >
              {s.icon}
              <span>{s.label}</span>
            </button>
          ))}
      </nav>
      <div className="kb-settings-mainwrap">
        <div className="kb-settings-pins" aria-hidden>
          {pinned.map((title) => (
            <div
              key={title.key}
              className="kb-settings-pinned"
              style={{ left: title.left, top: title.top }}
            >
              {title.text}
            </div>
          ))}
        </div>
        <div className="kb-settings-main" ref={setMain}>
          <AppearanceSection
            settings={settings}
            activeWorkspace={activeWorkspace}
            activePrivate={activePrivate}
            onUpdate={(patch) => update.mutate(patch)}
          />
          <DesignSection settings={settings} onUpdate={(patch) => update.mutate(patch)} />
          <LayoutSection settings={settings} onUpdate={(patch) => update.mutate(patch)} />
          <SearchSection settings={settings} onUpdate={(patch) => update.mutate(patch)} />
          <NewTabSection settings={settings} onUpdate={(patch) => update.mutate(patch)} />
          <SidebarWidgetsSection
            widgets={settings.sidebar_widgets}
            onUpdate={(patch) => update.mutate(patch)}
          />
          <PerformanceSection settings={settings} onUpdate={(patch) => update.mutate(patch)} />
          <DownloadsSection settings={settings} onUpdate={(patch) => update.mutate(patch)} />
          <PrivacySection
            settings={settings}
            activeContainer={activeContainer}
            sharing={activeSharing}
            onUpdate={(patch) => update.mutate(patch)}
          />
          <ContainersSection
            state={state}
            settings={settings}
            onUpdate={(patch) => update.mutate(patch)}
          />
          <NetworkSection container={activeContainer} sharing={activeSharing} settings={settings} />
          <CompatibilitySection
            profile={settings.user_agent_profile}
            overrides={settings.ua_site_overrides}
            onUpdate={(patch) => update.mutate(patch)}
          />
          <SiteDataSection state={state} workspaceId={activeWorkspace?.id ?? null} />
          <BookmarksSection
            workspaceId={activeWorkspace?.id ?? null}
            privateWorkspace={activePrivate}
          />
          <ImportSection
            workspaceId={activeWorkspace?.id ?? null}
            privateWorkspace={activePrivate}
          />
          <ExtensionsSection
            installed={settings.extensions}
            workspace={activeWorkspace}
            container={activeContainer}
            storeSearch={settings.extension_store_search}
            onUpdate={(patch) => update.mutate(patch)}
          />
          <VaultSection />
          <PasswordsSection />
          <AddressesSection settings={settings} onUpdate={(patch) => update.mutate(patch)} />
          <CardsSection settings={settings} onUpdate={(patch) => update.mutate(patch)} />
          <AiSection settings={settings} onUpdate={(patch) => update.mutate(patch)} />
          <KeyboardShortcutsSection
            keybindings={settings.keybindings}
            onChange={(patch) => update.mutate({ keybindings: patch })}
          />
          <BackupSection settings={settings} />
          <AboutSection />
        </div>
      </div>
    </div>
  )
}
