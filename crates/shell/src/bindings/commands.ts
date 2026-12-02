// Typed wrappers around `@tauri-apps/api/core` invoke() for every command
// exposed by `crates/shell/src-tauri/src/commands.rs`.
//
// Tauri 2 convention: JS-side arg keys are camelCase. The Rust-side function
// param `workspace_id: WorkspaceId` corresponds to `workspaceId` on the JS
// side. Passing snake_case from JS silently fails to deserialise.

import { Channel, invoke } from '@tauri-apps/api/core'
import type { CaptureInfo, CardSaved, PendingAddress, PendingCard } from '@/features/vault/lib/vaultMenu'
import type {
  Address,
  Container,
  ContainerId,
  SavedAddress,
  Card,
  CardDetails,
  SavedCard,
  RecoverOutcome,
  AiBookmarkHit,
  AiFetchResponse,
  AiGrouped,
  AiHistoryHit,
  AiModel,
  AiSearchResult,
  AiTab,
  AiTabRead,
  AiToolCall,
  StreamEvent,
  AccentColor,
  Background,
  BackupOptions,
  CanvasTarget,
  ImportSummary,
  SentItem,
  Bookmark,
  BookmarkFolder,
  BookmarkImportStats,
  ImportSource,
  HistoryImportStats,
  UsageSummary,
  CsvImportStats,
  BrowserState,
  CredentialSummary,
  CustomTheme,
  Decision,
  DownloadId,
  DownloadItem,
  BreachReport,
  CleanedLink,
  ClosedTabRecord,
  HistoryEntry,
  HistoryQuery,
  LinkAssessment,
  PaneBranch,
  SiteDataEntry,
  SiteDataKind,
  PrivacyMode,
  RequestType,
  SplitDir,
  Tab,
  TabFolder,
  TabFolderId,
  TabId,
  ThemeId,
  UpstreamProxy,
  UrlSuggestions,
  UserSettings,
  UserSettingsPatch,
  VaultStatus,
  WidgetId,
  Workspace,
  PageSource,
  SignupFieldInfo,
  WorkspaceId,
  WebviewMemory,
  Userscript,
  StagedExtension,
  ExtensionAction,
  Linked,
  SiteAccess,
  SiteProtection,
  PageBlocks,
  StoreOffer,
  UpdateSummary,
  SceneFileInfo,
  SceneFileContent,
  SceneWeather,
  AppUpdateStatus,
} from '@/bindings/types'

export const commands = {
  // -- queries --------------------------------------------------------------

  async getBrowserState(): Promise<BrowserState> {
    return invoke('get_browser_state')
  },

  async getWorkspace(id: WorkspaceId): Promise<Workspace> {
    return invoke('get_workspace', { id })
  },

  async getTab(id: TabId): Promise<Tab> {
    return invoke('get_tab', { id })
  },

  /** Query browsing history, newest-first. `query` filters and paginates;
   *  `workspace_id` scopes to one workspace (null = all). */
  async getHistory(query: Partial<HistoryQuery> = {}): Promise<HistoryEntry[]> {
    const full: HistoryQuery = {
      search: query.search ?? '',
      workspace_id: query.workspace_id ?? null,
      limit: query.limit ?? 0,
      offset: query.offset ?? 0,
    }
    return invoke('get_history', { query: full })
  },

  /** Delete specific history rows by id. */
  async deleteHistory(ids: number[]): Promise<void> {
    return invoke('delete_history', { ids })
  },

  /**
   * Check saved passwords against the Pwned Passwords data set. Each password
   * is hashed on this machine and only the first five characters of the hash
   * are sent; the match is decided locally. Requests go through the
   * workspace's proxy. Requires the vault unlocked.
   */
  async vaultCheckBreaches(
    workspaceId: WorkspaceId,
    vaultPassword: string | null,
  ): Promise<BreachReport> {
    return invoke('vault_check_breaches', { workspaceId, vaultPassword })
  },

  /** Recently closed tabs, newest first, for the palette's browsable list. */
  async listClosedTabs(limit: number): Promise<ClosedTabRecord[]> {
    return invoke('list_closed_tabs', { limit })
  },

  /**
   * Reopen one closed tab by row id, restoring the session captured at close.
   * Reopening it removes it from the list.
   */
  async reopenClosedTab(id: number): Promise<void> {
    return invoke('reopen_closed_tab', { id })
  },

  /** Drop one entry from Recently closed. */
  async forgetClosedTab(id: number): Promise<void> {
    return invoke('forget_closed_tab', { id })
  },

  /** Empty Recently closed, for one workspace when given. */
  async clearClosedTabs(workspaceId?: WorkspaceId): Promise<void> {
    return invoke('clear_closed_tabs', { workspaceId: workspaceId ?? null })
  },

  /**
   * Remove browsing history; `workspaceId` scopes the wipe (omit = all) and
   * `sinceUnix` (seconds) keeps visits older than that instant (null = all time).
   */
  async clearHistory(workspaceId?: WorkspaceId, sinceUnix: number | null = null): Promise<void> {
    return invoke('clear_history', { workspaceId: workspaceId ?? null, sinceUnix })
  },

  /**
   * Wipe the given kinds of site data from a container's store. `sinceUnix`
   * (seconds) keeps records last changed before that instant (null = all
   * time). Rejects an empty `kinds`.
   */
  async clearSiteData(
    containerId: ContainerId,
    kinds: ReadonlyArray<SiteDataKind>,
    sinceUnix: number | null = null,
  ): Promise<void> {
    return invoke('clear_site_data', { containerId, kinds, sinceUnix })
  },

  /** List the domains with stored site data in a container, sorted. */
  async listSiteData(containerId: ContainerId): Promise<SiteDataEntry[]> {
    return invoke('list_site_data', { containerId })
  },

  /** Remove all stored site data for one `domain` in a container. */
  async deleteSiteData(containerId: ContainerId, domain: string): Promise<void> {
    return invoke('delete_site_data', { containerId, domain })
  },

  // -- password vault -------------------------------------------------------

  /** Vault lock/setup/support status. */
  async vaultStatus(): Promise<VaultStatus> {
    return invoke('vault_status')
  },

  /** Touch ID unlock (creates the vault on first use). Returns unlocked state. */
  async vaultUnlock(): Promise<boolean> {
    return invoke('vault_unlock')
  },

  /** Drop the in-memory master key (re-lock). */
  async vaultLock(): Promise<void> {
    return invoke('vault_lock')
  },

  /** The public key the vault key is sealed to for recovery, if one is set. */
  async vaultRecoveryKey(): Promise<string | null> {
    return invoke('vault_recovery_key')
  },

  /** Seal the vault key to an age or SSH public key (biometric prompt). */
  async vaultSetRecoveryKey(publicKey: string, vaultPassword: string | null): Promise<string> {
    return invoke('vault_set_recovery_key', { publicKey, vaultPassword })
  },

  /** Delete the recovery copy (biometric prompt); false if cancelled. */
  async vaultRemoveRecoveryKey(vaultPassword: string | null): Promise<boolean> {
    return invoke('vault_remove_recovery_key', { vaultPassword })
  },

  /** Restore the vault key with a private key the user picks; with `force`
   *  even when it opens only some saved passwords. `newPassword` seals it
   *  again where a vault password is used. */
  async vaultRecover(
    passphrase: string | null,
    force: boolean,
    newPassword: string | null,
  ): Promise<RecoverOutcome> {
    return invoke('vault_recover', { passphrase, force, newPassword })
  },

  /** Erase every saved password and start a new vault, sealed with
   *  `newPassword` where a vault password is used; false if cancelled. */
  async vaultReset(newPassword: string | null): Promise<boolean> {
    return invoke('vault_reset', { newPassword })
  },

  /** Set up a vault sealed with a vault password. */
  async vaultCreatePassword(password: string): Promise<void> {
    return invoke('vault_create_password', { password })
  },

  async vaultUnlockPassword(password: string): Promise<void> {
    return invoke('vault_unlock_password', { password })
  },

  /** Saved addresses, opened with the vault key; needs the vault unlocked. */
  async addressList(): Promise<SavedAddress[]> {
    return invoke('address_list')
  },

  /** Save an address as a new one, or in place of `id`; returns its id. */
  async addressSave(id: number | null, address: Address): Promise<number> {
    return invoke('address_save', { id, address })
  },

  async addressDelete(id: number): Promise<void> {
    return invoke('address_delete', { id })
  },

  /** Saved cards' summaries; needs no unlock. */
  async cardList(): Promise<SavedCard[]> {
    return invoke('card_list')
  },

  /** Saved card `id` without its number; needs the vault unlocked. */
  async cardDetails(id: number): Promise<CardDetails> {
    return invoke('card_details', { id })
  },

  /** Save a card as a new one, or in place of `id`, where an empty number keeps the saved one. */
  async cardSave(id: number | null, card: Card): Promise<number> {
    return invoke('card_save', { id, card })
  },

  async cardDelete(id: number): Promise<void> {
    return invoke('card_delete', { id })
  },

  /** The card the tab's page submitted, waiting for user confirmation; never its number. */
  async cardCapturePending(tabId: TabId): Promise<PendingCard | null> {
    return invoke('card_capture_pending', { tabId })
  },

  /** Save the card `serial` names, or renew the saved one with its number. Needs the vault unlocked. */
  async cardCaptureSave(tabId: TabId, serial: number): Promise<CardSaved> {
    return invoke('card_capture_save', { tabId, serial })
  },

  async cardCaptureDismiss(tabId: TabId, serial: number): Promise<void> {
    return invoke('card_capture_dismiss', { tabId, serial })
  },

  /** The prompt closed unanswered; the tab's next one waits to be opened. */
  async cardCaptureHush(tabId: TabId): Promise<void> {
    return invoke('card_capture_hush', { tabId })
  },

  /** Fill saved card `id` into the card field report `token` names; asks Touch ID or the vault password. */
  async cardFill(tabId: TabId, id: number, token: string, vaultPassword: string | null): Promise<void> {
    return invoke('card_fill', { tabId, id, token, vaultPassword })
  },

  /** Whether any address is saved; needs no unlock. */
  async addressAny(): Promise<boolean> {
    return invoke('address_any')
  },

  /** Fill saved address `id` into the address field report `token` names. */
  async addressFill(tabId: TabId, id: number, token: string): Promise<void> {
    return invoke('address_fill', { tabId, id, token })
  },

  async releaseAddressField(tabId: TabId): Promise<void> {
    return invoke('release_address_field', { tabId })
  },

  /** The address the tab's page submitted, waiting for "Save address?". */
  async addressCapturePending(tabId: TabId): Promise<PendingAddress | null> {
    return invoke('address_capture_pending', { tabId })
  },

  /** Save the address `serial` names; false when a saved one holds it. */
  async addressCaptureSave(tabId: TabId, serial: number): Promise<boolean> {
    return invoke('address_capture_save', { tabId, serial })
  },

  /** The saved address the submitted one would update, if any; needs the vault unlocked. */
  async addressCaptureMatch(tabId: TabId, serial: number): Promise<SavedAddress | null> {
    return invoke('address_capture_match', { tabId, serial })
  },

  /** Update saved address `id` with what the submitted one holds differently. */
  async addressCaptureUpdate(tabId: TabId, serial: number, id: number): Promise<void> {
    return invoke('address_capture_update', { tabId, serial, id })
  },

  /** Drop the address `serial` names; the tab's next prompt waits to be opened. */
  async addressCaptureDismiss(tabId: TabId, serial: number): Promise<void> {
    return invoke('address_capture_dismiss', { tabId, serial })
  },

  /** The prompt closed unanswered: the next one waits to be opened. */
  async addressCaptureHush(tabId: TabId): Promise<void> {
    return invoke('address_capture_hush', { tabId })
  },

  async vaultChangePassword(current: string, next: string): Promise<void> {
    return invoke('vault_change_password', { current, new: next })
  },

  /** List saved credentials (no passwords), optionally filtered to one host. */
  async vaultList(host?: string): Promise<CredentialSummary[]> {
    return invoke('vault_list', { host: host ?? null })
  },

  /** Save or update a credential (encrypts the password). */
  async vaultSave(host: string, username: string, password: string): Promise<void> {
    return invoke('vault_save', { host, username, password })
  },

  /**
   * Generate a password with the OS CSPRNG. Lowercase letters are always
   * included and the length is clamped to 8..=128. Needs no vault unlock.
   */
  async generatePassword(
    length: number,
    uppercase: boolean,
    digits: boolean,
    symbols: boolean,
  ): Promise<string> {
    return invoke('generate_password', { length, uppercase, digits, symbols })
  },

  /** Decrypt and return one saved password (vault must be unlocked). */
  async vaultReveal(id: number): Promise<string> {
    return invoke('vault_reveal', { id })
  },

  /** Delete a saved credential. */
  async vaultDelete(id: number): Promise<void> {
    return invoke('vault_delete', { id })
  },

  /** Whether a login is saved for `host`. */
  async vaultHasCredentials(host: string): Promise<boolean> {
    return invoke('vault_has_credentials', { host })
  },

  /**
   * Pick a password CSV (Chrome/Firefox/Safari export) and merge it into the
   * vault after a biometric confirm; upserts by site + username. Null on
   * cancel.
   */
  async vaultImportCsv(vaultPassword: string | null): Promise<CsvImportStats | null> {
    return invoke('vault_import_csv', { vaultPassword })
  },

  /**
   * Write every saved login to a plaintext CSV at a chosen path, after a
   * biometric confirm. Resolves false on cancel.
   */
  async vaultExportCsv(vaultPassword: string | null): Promise<boolean> {
    return invoke('vault_export_csv', { vaultPassword })
  },

  /** Saved logins for `host` (id + username only, no unlock) for the picker. */
  async autofillCandidates(host: string): Promise<CredentialSummary[]> {
    return invoke('autofill_candidates', { host })
  },

  /** Fill a tab's login form with a saved credential (password injected
   *  backend-side; vault must be unlocked and the host must match). */
  async autofillFill(tabId: TabId, credentialId: number): Promise<void> {
    return invoke('autofill_fill', { tabId, credentialId })
  },

  // -- URL-bar suggestions --------------------------------------------------

  /** Suggestions for the address bar: past searches + ranked sites for the
   *  workspace, both filtered by `query`. */
  async getUrlSuggestions(query: string, workspaceId: WorkspaceId): Promise<UrlSuggestions> {
    return invoke('get_url_suggestions', { query, workspaceId })
  },

  /** Remember a search (no-op when the workspace is private). */
  async recordSearch(query: string, workspaceId: WorkspaceId): Promise<void> {
    return invoke('record_search', { query, workspaceId })
  },

  /** Forget a remembered search. */
  async deleteSearch(query: string): Promise<void> {
    return invoke('delete_search', { query })
  },

  // -- "Save password?" capture ----------------------------------

  /** Encrypt + save the tab's pending captured login (vault must be unlocked). */
  async captureSave(tabId: TabId): Promise<void> {
    return invoke('capture_save', { tabId })
  },

  /** Discard the tab's pending captured login. */
  async captureDismiss(tabId: TabId): Promise<void> {
    return invoke('capture_dismiss', { tabId })
  },

  /** The tab's pending captured login (host + username, no password), or null. */
  async capturePending(tabId: TabId): Promise<CaptureInfo | null> {
    return invoke('capture_pending', { tabId })
  },

  async getSettings(): Promise<UserSettings> {
    return invoke('get_settings')
  },

  // -- workspace mutations --------------------------------------------------

  async createWorkspace(name: string, accent: AccentColor): Promise<Workspace> {
    return invoke('create_workspace', { name, accent })
  },

  /**
   * Create a private workspace. Its tabs use a non-persistent data
   * store and the workspace is never written to disk.
   */
  async createPrivateWorkspace(name: string, accent: AccentColor): Promise<Workspace> {
    return invoke('create_private_workspace', { name, accent })
  },

  async renameWorkspace(id: WorkspaceId, name: string): Promise<Workspace> {
    return invoke('rename_workspace', { id, name })
  },

  /** `container`, the saved one only this workspace uses, is deleted with it. */
  async deleteWorkspace(id: WorkspaceId, container: ContainerId | null): Promise<void> {
    return invoke('delete_workspace', { id, container })
  },

  async recolorWorkspace(id: WorkspaceId, accent: AccentColor): Promise<Workspace> {
    return invoke('recolor_workspace', { id, accent })
  },

  /** Set or clear a folder's icon (encoded `glyph:`/`glyph-fill:`/`emoji:`). */
  async setTabFolderIcon(
    workspaceId: WorkspaceId,
    folderId: TabFolderId,
    icon: string | null,
  ): Promise<void> {
    return invoke('set_tab_folder_icon', { workspaceId, folderId, icon })
  },

  /** Set or clear a workspace's icon (encoded `glyph:`/`glyph-fill:`/`emoji:`). */
  async setWorkspaceIcon(id: WorkspaceId, icon: string | null): Promise<void> {
    return invoke('set_workspace_icon', { id, icon })
  },

  /** Set or clear a workspace's custom flat dot colour (null = preset). */
  async setWorkspaceCustomAccent(
    id: WorkspaceId,
    color: string | null,
  ): Promise<Workspace> {
    return invoke('set_workspace_custom_accent', { id, color })
  },

  /** Native image picker -> wallpaper store; resolves the asset hash, or
   *  null when the user cancels. */
  async importWallpaper(): Promise<string | null> {
    return invoke('import_wallpaper')
  },

  /** The weather now at a landmark scene's place, asked through the workspace's route; null when there is none. */
  async sceneWeather(workspace: WorkspaceId, scene: string): Promise<SceneWeather | null> {
    return invoke('scene_weather', { workspace, scene })
  },

  /** The drop-in scene files kept, by name. */
  async listSceneFiles(): Promise<SceneFileInfo[]> {
    return invoke('list_scene_files')
  },

  /** Reads a scene file's text without keeping it; rejects a file that is not one. */
  async checkSceneFile(text: string): Promise<SceneFileContent> {
    return invoke('check_scene_file', { text })
  },

  /** Keeps a scene file's text, replacing the one of the same name. */
  async addSceneFile(text: string): Promise<SceneFileInfo> {
    return invoke('add_scene_file', { text })
  },

  async readSceneFile(id: string): Promise<SceneFileContent> {
    return invoke('read_scene_file', { id })
  },

  /** Takes the scene out of every workspace, then deletes its file. */
  async removeSceneFile(id: string): Promise<void> {
    return invoke('remove_scene_file', { id })
  },

  /** Set or clear a workspace's custom background (null = theme default). */
  async setWorkspaceBackground(
    id: WorkspaceId,
    background: Background | null,
  ): Promise<Workspace> {
    return invoke('set_workspace_background', { id, background })
  },

  async setActiveWorkspace(id: WorkspaceId): Promise<void> {
    return invoke('set_active_workspace', { id })
  },

  /**
   * Change a container's privacy mode. The server updates its proxy and
   * re-applies the engine content filter to its workspaces' open tabs.
   */
  async setContainerPrivacyMode(id: ContainerId, mode: PrivacyMode): Promise<Container> {
    return invoke('set_container_privacy_mode', { id, mode })
  },

  /** Set (or clear, with `null`) a container's upstream proxy. */
  async setContainerUpstream(id: ContainerId, upstream: UpstreamProxy | null): Promise<Container> {
    return invoke('set_container_upstream', { id, upstream })
  },

  /** Switch a container's Lockdown Mode; its workspaces' open web pages rebuild. */
  async setContainerLockdown(id: ContainerId, enabled: boolean): Promise<Container> {
    return invoke('set_container_lockdown', { id, enabled })
  },

  /** Add a container named "New container" (numbered when taken), linked to nothing. */
  async createContainer(): Promise<Container> {
    return invoke('create_container')
  },

  /** Delete a container: its workspaces move to Global and its site data goes. */
  async deleteContainer(id: ContainerId): Promise<void> {
    return invoke('delete_container', { id })
  },

  /** Rename a container; Global keeps its name. */
  async renameContainer(id: ContainerId, name: string): Promise<Container> {
    return invoke('rename_container', { id, name })
  },

  /** Link a workspace to another saved container; its pages reopen there. */
  async setWorkspaceContainer(id: WorkspaceId, container: ContainerId): Promise<Workspace> {
    return invoke('set_workspace_container', { id, container })
  },

  /** Give a workspace a new container named after it; its pages reopen there. */
  async createWorkspaceContainer(id: WorkspaceId): Promise<Workspace> {
    return invoke('create_workspace_container', { id })
  },

  /** Probe an upstream proxy for reachability. Rejects with the failure reason. */
  async testUpstream(upstream: UpstreamProxy): Promise<void> {
    return invoke('test_upstream', { upstream })
  },

  /** Whether the built-in Tor client is compiled into this build. */
  async torAvailable(): Promise<boolean> {
    return invoke('tor_available')
  },

  // -- tab mutations --------------------------------------------------------

  async createTab(workspaceId: WorkspaceId, url: string): Promise<Tab> {
    return invoke('create_tab', { workspaceId, url })
  },

  /**
   * Like {@link createTab} but the new tab is always loose (outside any folder),
   * ignoring the workspace's selected folder. Backs the explicit "+ New tab"
   * button.
   */
  async createLooseTab(workspaceId: WorkspaceId, url: string): Promise<Tab> {
    return invoke('create_loose_tab', { workspaceId, url })
  },

  /**
   * Split the workspace's focused pane along `dir`, opening `url` in the new
   * pane and focusing it. `placeNewFirst` puts the new pane in the left/top
   * slot. Returns the created tab.
   */
  async splitPane(
    workspaceId: WorkspaceId,
    dir: SplitDir,
    placeNewFirst: boolean,
    url: string,
  ): Promise<Tab> {
    return invoke('split_pane', { workspaceId, dir, placeNewFirst, url })
  },

  /**
   * Set the divider ratio (permille, 0..1000) of the split reached by `path`
   * from the workspace's pane-tree root.
   */
  async setPaneRatio(workspaceId: WorkspaceId, path: PaneBranch[], ratio: number): Promise<void> {
    return invoke('set_pane_ratio', { workspaceId, path, ratio })
  },

  /** Collapse all splits in a workspace back to a single pane (focused tab). */
  async unsplitPanes(workspaceId: WorkspaceId): Promise<void> {
    return invoke('unsplit_panes', { workspaceId })
  },

  /**
   * Split the `targetTab` pane along `dir` with the already-open `movedTab`
   * (dragged from the tab list onto a pane). `placeNewFirst` puts the moved tab
   * in the left/top slot.
   */
  async splitPaneWith(
    workspaceId: WorkspaceId,
    targetTab: TabId,
    dir: SplitDir,
    placeNewFirst: boolean,
    movedTab: TabId,
  ): Promise<void> {
    return invoke('split_pane_with', { workspaceId, targetTab, dir, placeNewFirst, movedTab })
  },

  /**
   * Replace the `targetTab` pane's tab with the already-open `movedTab`
   * (dragged onto a pane's centre). A throwaway placeholder in that pane is
   * closed; a real page is kept as a background tab.
   */
  async replacePaneLeaf(
    workspaceId: WorkspaceId,
    targetTab: TabId,
    movedTab: TabId,
  ): Promise<void> {
    return invoke('replace_pane_leaf', { workspaceId, targetTab, movedTab })
  },

  /**
   * Close a tab. `returnTo` (the window's MRU previous tab, see lib/tabMru)
   * is activated in the same transition when this is a plain close of the
   * active tab; the backend ignores it for split-pane closes and stale or
   * cross-workspace targets. Closing a pane in a split shows the first of
   * `recent` (most recent first) not already in a pane in its place.
   */
  async closeTab(id: TabId, returnTo: TabId | null = null, recent: TabId[] = []): Promise<void> {
    return invoke('close_tab', { id, returnTo, recent })
  },

  /** Reopen the most-recently-closed tab (in its original workspace). */
  async restoreClosedTab(): Promise<void> {
    return invoke('restore_closed_tab')
  },

  /** Open `url` in a new tab without switching to it. */
  async createBackgroundTab(workspaceId: WorkspaceId, url: string): Promise<Tab> {
    return invoke('create_background_tab', { workspaceId, url })
  },

  async createRelatedTab(workspaceId: WorkspaceId, url: string): Promise<Tab> {
    return invoke('create_related_tab', { workspaceId, url })
  },

  /** Set the swipe-nav indicator colour; stored for new tabs and
   *  pushed into every live tab webview. */
  async setSwipeAccent(color: string): Promise<void> {
    return invoke('set_swipe_accent', { color })
  },

  /** Detach a tab into a new workspace shown in its own window. `name`/`accent`
   *  seed the new workspace; a private tab detaches into a new private window. */
  async moveTabToNewWindow(tabId: TabId, name: string, accent: AccentColor): Promise<void> {
    return invoke('move_tab_to_new_window', { tabId, name, accent })
  },

  /** Move a tab into an existing workspace. Refuses to move a private tab into a
   *  persistent workspace; the session (history/scroll) is carried across. */
  async moveTabToWorkspace(tabId: TabId, workspaceId: WorkspaceId): Promise<void> {
    return invoke('move_tab_to_workspace', { tabId, workspaceId })
  },

  /** Reload a tab bypassing the HTTP cache. */
  async tabHardReload(id: TabId): Promise<void> {
    return invoke('tab_hard_reload', { id })
  },

  /**
   * Adjust the page zoom for the site a tab is showing. The new zoom is
   * remembered for that host; `'reset'` forgets it. A page with no host is
   * left alone.
   */
  async tabZoom(id: TabId, kind: 'in' | 'out' | 'reset'): Promise<void> {
    return invoke('tab_zoom', { id, kind })
  },

  /** Switch `site`, the site the tab showed, then reload the tab. */
  async tabSetSiteProtection(id: TabId, site: string, protection: SiteProtection): Promise<void> {
    return invoke('tab_set_site_protection', { id, site, protection })
  },

  async siteProtectionSession(): Promise<Record<string, SiteProtection>> {
    return invoke('site_protection_session')
  },

  /** What was blocked on the page in the current tab. */
  async tabPageBlocks(id: TabId): Promise<PageBlocks> {
    return invoke('tab_page_blocks', { id })
  },

  /** Forget one site's remembered zoom. */
  async zoomForgetSite(host: string): Promise<void> {
    return invoke('zoom_forget_site', { host })
  },

  async reorderTabs(workspaceId: WorkspaceId, order: TabId[]): Promise<void> {
    return invoke('reorder_tabs', { workspaceId, order })
  },

  async pinTab(id: TabId, pinned: boolean): Promise<Tab> {
    return invoke('pin_tab', { id, pinned })
  },

  /** Copy plain text to the system clipboard (native pasteboard). */
  async copyText(text: string): Promise<void> {
    return invoke('copy_text', { text })
  },

  /**
   * Strip a link's tracking parameters. An unparseable or non-web link
   * comes back untouched with nothing removed.
   */
  async cleanLink(url: string): Promise<CleanedLink> {
    return invoke('clean_link', { url })
  },

  /** `url` as Wis follows it: without tracking parameters unless its site has blocking off. */
  async cleanFollowedLink(url: string): Promise<string> {
    return invoke('clean_followed_link', { url })
  },

  /** Per-webview WebContent process memory footprints (task manager). */
  async listWebviewMemory(): Promise<WebviewMemory[]> {
    return invoke('list_webview_memory')
  },

  // -- tab folders ----------------------------------------------------------

  async createTabFolder(
    workspaceId: WorkspaceId,
    name: string,
    accent: AccentColor,
  ): Promise<TabFolder> {
    return invoke('create_tab_folder', { workspaceId, name, accent })
  },
  async renameTabFolder(
    workspaceId: WorkspaceId,
    folderId: TabFolderId,
    name: string,
  ): Promise<void> {
    return invoke('rename_tab_folder', { workspaceId, folderId, name })
  },
  async recolorTabFolder(
    workspaceId: WorkspaceId,
    folderId: TabFolderId,
    accent: AccentColor,
  ): Promise<void> {
    return invoke('recolor_tab_folder', { workspaceId, folderId, accent })
  },
  async setTabFolderCollapsed(
    workspaceId: WorkspaceId,
    folderId: TabFolderId,
    collapsed: boolean,
  ): Promise<void> {
    return invoke('set_tab_folder_collapsed', { workspaceId, folderId, collapsed })
  },
  async deleteTabFolder(workspaceId: WorkspaceId, folderId: TabFolderId): Promise<void> {
    return invoke('delete_tab_folder', { workspaceId, folderId })
  },
  async reorderTabFolders(workspaceId: WorkspaceId, order: TabFolderId[]): Promise<void> {
    return invoke('reorder_tab_folders', { workspaceId, order })
  },
  async assignTabToFolder(tabId: TabId, folderId: TabFolderId | null): Promise<void> {
    return invoke('assign_tab_to_folder', { tabId, folderId })
  },
  async selectTabFolder(workspaceId: WorkspaceId, folderId: TabFolderId | null): Promise<void> {
    return invoke('select_tab_folder', { workspaceId, folderId })
  },

  async setActiveTab(id: TabId): Promise<void> {
    return invoke('set_active_tab', { id })
  },

  /**
   * Navigate an existing tab's child webview to `url`. State is updated
   * even if the webview hasn't been spun up yet: the next reconcile
   * pass picks up the new URL.
   */
  async navigateTab(id: TabId, url: string): Promise<void> {
    return invoke('navigate_tab', { id, url })
  },

  /**
   * Apply a CSS-style corner radius to a tab's native webview surface so its
   * edges match the rounded chrome. macOS only; other platforms no-op.
   */
  async setWebviewCornerRadius(label: string, radius: number): Promise<void> {
    return invoke('set_webview_corner_radius', { label, radius })
  },

  /** How far a canvas tab reaches below its pane, and the pane's corner radius. */
  async setCanvasGround(label: string, bottom: number, radius: number): Promise<void> {
    return invoke('set_canvas_ground', { label, bottom, radius })
  },

  /**
   * Create a tab's child webview server-side so the per-workspace
   * `WKWebsiteDataStore` identifier is actually applied.
   */
  async createTabWebview(args: {
    windowLabel: string
    label: string
    url: string
    workspaceId: WorkspaceId
    tabId: TabId
    x: number
    y: number
    width: number
    height: number
    /**
     * Serialized WKWebView `interactionState` from a slept webview (read via
     * `tabInteractionState`); when set, the webview starts on about:blank
     * and the restore performs the navigation with history, scroll, and
     * form state intact.
     */
    restoreState: string | null
  }): Promise<void> {
    return invoke('create_tab_webview', args)
  },

  /**
   * Destroy a tab's native webview, tearing down its WebKit content process
   * first. Use for every tab webview destroy.
   */
  async closeTabWebview(label: string): Promise<void> {
    return invoke('close_tab_webview', { label })
  },

  /** Show or hide a tab's native webview held by this window. */
  async setTabWebviewShown(label: string, shown: boolean): Promise<void> {
    return invoke('set_tab_webview_shown', { label, shown })
  },

  /**
   * Read a tab webview's serialized session (WKWebView `interactionState`,
   * base64) for restoring after sleep. Null when unavailable.
   */
  async tabInteractionState(id: TabId): Promise<string | null> {
    return invoke('tab_interaction_state', { id })
  },

  /**
   * Persist a tab's serialized session (WKWebView `interactionState`, base64)
   * to disk, so its back/forward history + scroll survive a full restart.
   * Called just before a background webview is discarded (sleep). Private tabs
   * are skipped backend-side.
   */
  async persistTabSession(tabId: TabId, stateB64: string): Promise<void> {
    return invoke('persist_tab_session', { tabId, stateB64 })
  },

  // -- downloads --------------------------------------------------------------

  /** Downloads newest first: this session's items, then persisted history. */
  async listDownloads(): Promise<DownloadItem[]> {
    return invoke('list_downloads')
  },

  /** Remove one download from the list and history (the file is untouched). */
  async removeDownload(id: DownloadId): Promise<void> {
    return invoke('remove_download', { id })
  },

  /** Cancel an in-flight download and discard its partial file (macOS). */
  async cancelDownload(id: DownloadId): Promise<void> {
    return invoke('cancel_download', { id })
  },

  /** Remove several downloads from the list and history (files untouched). */
  async removeDownloads(ids: DownloadId[]): Promise<void> {
    return invoke('remove_downloads', { ids })
  },

  /**
   * Open a completed download with its default app. Resolves `false` when
   * the file is no longer at its recorded path (moved or deleted).
   */
  async openDownload(id: DownloadId): Promise<boolean> {
    return invoke('open_download', { id })
  },

  /** Reveal a completed download in Finder. Same semantics as `openDownload`. */
  async revealDownload(id: DownloadId): Promise<boolean> {
    return invoke('reveal_download', { id })
  },

  /**
   * Set a tab webview's position and size atomically in one IPC round-trip.
   */
  async setTabWebviewBounds(
    label: string,
    x: number,
    y: number,
    width: number,
    height: number,
  ): Promise<void> {
    return invoke('set_tab_webview_bounds', { label, x, y, width, height })
  },

  /** Read the current URL of a tab's native webview by label. */
  async webviewUrl(label: string): Promise<string | null> {
    return invoke('webview_url', { label })
  },

  /**
   * Sync a tab's stored URL to where the webview actually navigated
   * (in-page link clicks, history hops). State-only; does not call
   * `webview.navigate` again: see `navigateTab` for more information.
   */
  async syncTabUrl(id: TabId, url: string): Promise<void> {
    return invoke('sync_tab_url', { id, url })
  },

  // -- nav controls + state pokes ---------------------------------

  /** Update a tab's title from the chrome side. */
  async updateTabTitle(id: TabId, title: string): Promise<void> {
    return invoke('update_tab_title', { id, title })
  },

  /** Explicitly set a tab's loading flag. */
  async updateTabLoading(id: TabId, loading: boolean): Promise<void> {
    return invoke('update_tab_loading', { id, loading })
  },

  /** Reload the tab's native webview. */
  async tabReload(id: TabId): Promise<void> {
    return invoke('tab_reload', { id })
  },

  /** Stop the tab's in-flight page load. */
  async tabStop(id: TabId): Promise<void> {
    return invoke('tab_stop', { id })
  },

  /** Toggle reader mode on a tab. Enter transforms the page; exit reloads it. */
  async tabSetReader(id: TabId, enabled: boolean): Promise<void> {
    return invoke('tab_set_reader', { id, enabled })
  },

  /**
   * Translate a tab's page on-device, or restore the original. Rejects with
   * the reason when Wis won't translate the page.
   */
  async tabSetTranslated(id: TabId, enabled: boolean): Promise<void> {
    return invoke('tab_set_translated', { id, enabled })
  },

  /** History back in the tab. No-ops at start of history. */
  async tabGoBack(id: TabId): Promise<void> {
    return invoke('tab_go_back', { id })
  },

  /** Capture a tab into the hover-preview cache. */
  async stashTabPreview(id: TabId): Promise<void> {
    return invoke('stash_tab_preview', { id })
  },

  /** The hover preview for a tab as a PNG data URL, or null (placeholder). */
  async captureTabPreview(id: TabId): Promise<string | null> {
    return invoke('capture_tab_preview', { id })
  },

  /** History forward in the tab. No-ops at end of history. */
  async tabGoForward(id: TabId): Promise<void> {
    return invoke('tab_go_forward', { id })
  },

  /**
   * Open the macOS print panel for the tab (Cmd+P).
   */
  async printActiveTab(id: TabId): Promise<void> {
    return invoke('print_active_tab', { id })
  },

  /**
   * Capture and copy to the clipboard, holding it for a later Save. `mode`:
   * 'visible' (tab content), 'window' (whole browser frame), or 'region' (a
   * `rect` crop of the window, in content-area CSS px from the selection
   * overlay). Resolves true when a capture was made.
   */
  async captureToClipboard(
    id: TabId,
    mode: 'visible' | 'region' | 'window',
    rect?: { x: number; y: number; width: number; height: number },
  ): Promise<boolean> {
    return invoke('capture_to_clipboard', { id, mode, rect: rect ?? null })
  },

  /** Save the most recent screenshot to a chosen file. Null if none / cancelled. */
  async saveLastScreenshot(): Promise<string | null> {
    return invoke('save_last_screenshot')
  },

  /**
   * Fetch the image at `src` through the workspace's proxy and write it
   * wherever the save panel points. `null` when the panel is cancelled.
   */
  async saveImageAs(workspaceId: WorkspaceId, src: string): Promise<string | null> {
    return invoke('save_image_as', { workspaceId, src })
  },

  /** Fetch the image at `src` and put it on the clipboard as an image. */
  async copyImage(workspaceId: WorkspaceId, src: string): Promise<void> {
    return invoke('copy_image', { workspaceId, src })
  },

  /** The workspace's canvases, the one opened last first. */
  async canvasTargets(workspaceId: WorkspaceId): Promise<CanvasTarget[]> {
    return invoke('canvas_targets', { workspaceId })
  },

  /**
   * Send `item` to the canvas `canvasId`, a new one when `fresh`, or else the
   * one opened last (a new one when there is none). Resolves to its name.
   */
  async sendToCanvas(
    workspaceId: WorkspaceId,
    canvasId: string | null,
    fresh: boolean,
    item: SentItem,
  ): Promise<string> {
    return invoke('send_to_canvas', { workspaceId, canvasId, fresh, item })
  },

  /** Send the image at `src` like `sendToCanvas`; its card is called `name`. */
  async sendImageToCanvas(
    workspaceId: WorkspaceId,
    canvasId: string | null,
    fresh: boolean,
    src: string,
    name: string,
  ): Promise<string> {
    return invoke('send_image_to_canvas', { workspaceId, canvasId, fresh, src, name })
  },

  /**
   * Download `url` in the tab's own session, asking where it goes. A link is
   * cleaned as following it would be; a source is saved as the page loaded it.
   */
  async saveUrlAs(tabId: TabId, url: string, target: 'link' | 'source'): Promise<void> {
    return invoke('save_url_as', { tabId, url, target })
  },

  /**
   * Have the engine write a complete single-file archive of a tab's loaded
   * page, wherever the save panel points. `null` when it is cancelled.
   * Saved as `.webarchive` on macOS, and `.mhtml` elsewhere.
   */
  async savePageArchive(id: TabId, title: string, url: string): Promise<string | null> {
    return invoke('save_page_archive', { id, title, url })
  },

  /**
   * Open the web inspector on a tab.
   */
  async inspectTab(id: TabId): Promise<void> {
    return invoke('inspect_tab', { id })
  },

  /**
   * Capture `id`'s document and hold it for `sourceTab`. The capture is
   * the live DOM, not the bytes the server sent.
   */
  async capturePageSource(id: TabId): Promise<void> {
    return invoke('capture_page_source', { id })
  },

  /** The capture taken from a tab, or null once it has been dropped. */
  async pageSource(tab: TabId): Promise<PageSource | null> {
    return invoke('page_source', { tab })
  },

  /**
   * Generate a password the field's own `passwordrules` and `maxlength`
   * allow, so the site does not reject it on submit.
   */
  async generatePasswordForField(rules: string | null, maxLength: number | null): Promise<string> {
    return invoke('generate_password_for_field', { rules, maxLength })
  },

  /** Stop a tab's page reporting where its offer's field is, once the offer closes. */
  async releaseSignupField(tabId: TabId): Promise<void> {
    return invoke('release_signup_field', { tabId })
  },

  /** The password field last focused in a tab's page, while it is still there. */
  async signupField(tabId: TabId): Promise<SignupFieldInfo | null> {
    return invoke('signup_field', { tabId })
  },

  /** Put a generated password into a tab's empty password fields. */
  async fillGeneratedPassword(tabId: TabId, password: string): Promise<void> {
    return invoke('fill_generated_password', { tabId, password })
  },

  /** Drop the highlight the page menu left behind in a tab. */
  async clearMenuSelection(tabId: TabId): Promise<void> {
    return invoke('clear_menu_selection', { tabId })
  },

  /**
   * Open an http(s) URL in the OS default browser (a full, separate browser).
   * An exit hatch for pages the embedded engine can't fully handle, e.g.
   * Widevine-protected video.
   */
  async openInExternalBrowser(url: string): Promise<void> {
    return invoke('open_in_external_browser', { url })
  },

  /** Where a Wis update stands; changes arrive as `wis-update-status`. */
  async updateStatus(): Promise<AppUpdateStatus> {
    return invoke('update_status')
  },

  /** Check for an update now; the outcome arrives as `wis-update-status`. */
  async updateCheckNow(): Promise<void> {
    return invoke('update_check_now')
  },

  /** Hide the sidebar card until the next launch. */
  async updateDismiss(): Promise<void> {
    return invoke('update_dismiss')
  },

  /** Install the downloaded update and restart into it. */
  async updateRestart(): Promise<void> {
    return invoke('update_restart')
  },

  /** True when Wis is the OS default browser. Best-effort; unknown reads false. */
  async defaultBrowserStatus(): Promise<boolean> {
    return invoke('default_browser_status')
  },

  /**
   * Ask the OS to make Wis the default browser. macOS shows the system
   * confirmation dialog; Windows registers Wis and opens Settings > Default
   * apps for the user to complete; Linux applies via xdg-settings.
   */
  async setDefaultBrowser(): Promise<void> {
    return invoke('set_default_browser')
  },

  /**
   * One-shot handover of URLs opened from other apps before the chrome
   * mounted. Marks the external-open pipe live; later opens arrive as
   * `wis-open-external` events.
   */
  async drainExternalUrls(): Promise<string[]> {
    return invoke('drain_external_urls')
  },

  /** The workspace a link from another app goes to by the user's rules. */
  async routeExternalLink(url: string): Promise<WorkspaceId | null> {
    return invoke('route_external_link', { url })
  },

  /**
   * Open widget `id`'s quick-launch panel: a floating webview above the tab
   * webviews, sharing the active workspace's data store and proxy. Reveals
   * the existing panel when it is already live.
   */
  async openWidgetPanel(
    id: WidgetId,
    url: string,
    x: number,
    y: number,
    width: number,
    height: number,
    dark: boolean,
  ): Promise<void> {
    return invoke('open_widget_panel', { id, url, x, y, width, height, dark })
  },

  /**
   * Re-show widget `id`'s hidden panel without navigating (in-page state
   * kept). Returns false when it isn't live; the caller should open it.
   */
  async showWidgetPanel(
    id: WidgetId,
    x: number,
    y: number,
    width: number,
    height: number,
  ): Promise<boolean> {
    return invoke('show_widget_panel', { id, x, y, width, height })
  },

  /** Hide widget `id`'s panel, keeping the page alive for instant re-show. */
  async hideWidgetPanel(id: WidgetId): Promise<void> {
    return invoke('hide_widget_panel', { id })
  },

  /** Reposition/resize widget `id`'s panel. No-op when it isn't live. */
  async setWidgetPanelBounds(
    id: WidgetId,
    x: number,
    y: number,
    width: number,
    height: number,
  ): Promise<void> {
    return invoke('set_widget_panel_bounds', { id, x, y, width, height })
  },

  /** Close widget `id`'s panel. No-op when it isn't live. */
  async closeWidgetPanel(id: WidgetId): Promise<void> {
    return invoke('close_widget_panel', { id })
  },

  /** Close every live widget panel (workspace switch, dock unmount). */
  async closeAllWidgetPanels(): Promise<void> {
    return invoke('close_all_widget_panels')
  },

  /** Widget ids of the live panel webviews (visible or hidden). */
  async listWidgetPanels(): Promise<WidgetId[]> {
    return invoke('list_widget_panels')
  },

  /**
   * Hard-reload widget `id`'s panel (native, cache-bypassing). Works even
   * when the page is hung and injected JS would never run.
   */
  async reloadWidgetPanel(id: WidgetId): Promise<void> {
    return invoke('reload_widget_panel', { id })
  },

  /** Navigate widget `id`'s live panel (e.g. re-applying a theme-dependent
   *  query parameter). No-op when the panel isn't live. */
  async navigateWidgetPanel(id: WidgetId, url: string): Promise<void> {
    return invoke('navigate_widget_panel', { id, url })
  },

  // -- video popout -----------------------------------------------------------

  /**
   * Pop tab webview `label`'s playing video out into the floating
   * always-on-top mini player. The page confirms via the native enter
   * handshake; without a suitable video the webview just stays hidden.
   * `geometry` is the remembered position of the previous popout, if any;
   * the size always starts from the predefined default. `fromMenu` pops out
   * the video the page menu was opened on.
   */
  async openVideoPopout(
    label: string,
    geometry: { x: number; y: number } | null,
    fromMenu = false,
  ): Promise<void> {
    return invoke('open_video_popout', {
      label,
      x: geometry?.x ?? null,
      y: geometry?.y ?? null,
      fromMenu,
    })
  },

  /**
   * Restore tab webview `label` out of the popout (styling unwound, webview
   * back in the main window, hidden). Safe to call in any popout phase.
   */
  async closeVideoPopout(label: string): Promise<void> {
    return invoke('close_video_popout', { label })
  },

  // -- tab audio --------------------------------------------------------------

  /** Mute or unmute a tab's page (engine-level; survives sleep/wake). */
  async setTabMuted(id: TabId, muted: boolean): Promise<void> {
    return invoke('set_tab_muted', { id, muted })
  },

  /** Current audible + muted tab uuids, for the chrome's initial render. */
  async tabAudioState(): Promise<{ audible: string[]; muted: string[] }> {
    return invoke('tab_audio_state')
  },

  /** Tabs doing work in the background right now, which sleep spares. */
  async tabBusyState(): Promise<{ seq: number; ids: TabId[] }> {
    return invoke('tab_busy_state')
  },

  /** Mute or unmute widget `id`'s panel page (pings stay silent too). */
  async setWidgetPanelMuted(id: WidgetId, muted: boolean): Promise<void> {
    return invoke('set_widget_panel_muted', { id, muted })
  },

  /** Whether widget `id` is currently muted. */
  async widgetPanelMuted(id: WidgetId): Promise<boolean> {
    return invoke('widget_panel_muted', { id })
  },

  // -- custom themes ----------------------------------------------------------

  /** Activate a custom theme (null = built-in presets). */
  async setActiveTheme(id: ThemeId | null): Promise<void> {
    return invoke('set_active_theme', { id })
  },

  /** Save a theme as a .wistheme file. Resolves false on cancel. */
  async exportTheme(theme: CustomTheme): Promise<boolean> {
    return invoke('export_theme', { theme })
  },

  /** Open and validate a .wistheme file; null on cancel. The returned theme
   *  carries a fresh id and is not yet in settings. */
  async importTheme(): Promise<CustomTheme | null> {
    return invoke('import_theme')
  },

  /** Encode a theme as a portable share code (`wis-theme:<base64>`). */
  async encodeThemeCode(theme: CustomTheme): Promise<string> {
    return invoke('encode_theme_code', { theme })
  },

  /** Decode a share code into a theme with a fresh id; rejects malformed input. */
  async decodeThemeCode(code: string): Promise<CustomTheme> {
    return invoke('decode_theme_code', { code })
  },

  // -- encrypted backup -----------------------------------------------------

  /** Export the selected categories to a passphrase-encrypted `.wisbackup`
   *  file via a save panel. Resolves false on cancel. */
  async exportBackup(
    passphrase: string,
    options: BackupOptions,
    vaultPassword: string | null,
  ): Promise<boolean> {
    return invoke('export_backup', { passphrase, options, vaultPassword })
  },

  /** Open a `.wisbackup` file, decrypt it with `passphrase`, apply the profile
   *  graph natively, and return a summary (incl. the settings to apply). Null
   *  on cancel; throws on a wrong passphrase or a corrupted file. */
  async importBackup(passphrase: string, vaultPassword: string | null): Promise<ImportSummary | null> {
    return invoke('import_backup', { passphrase, vaultPassword })
  },

  // -- AI (BYOK) ------------------------------------------------------------

  /** Store the provider API key in the OS keystore. Rejects an empty key. */
  async aiSetKey(key: string): Promise<void> {
    return invoke('ai_set_key', { key })
  },

  /** Whether a provider API key is stored. */
  async aiKeyPresent(): Promise<boolean> {
    return invoke('ai_key_present')
  },

  /** The configured provider's models. */
  async aiListModels(workspaceId: WorkspaceId): Promise<AiModel[]> {
    return invoke('ai_list_models', { workspaceId })
  },

  /** Remove the stored provider API key. */
  async aiClearKey(): Promise<void> {
    return invoke('ai_clear_key')
  },

  /** Stream a chat completion; deltas arrive on `onEvent`. Model/provider come
   *  from settings, the key from the keystore. `request_id` is the caller's
   *  handle for `aiCancel`. */
  async aiChat(
    args: {
      workspace_id: WorkspaceId
      request_id: string
      messages: {
        role: 'system' | 'user' | 'assistant' | 'tool'
        content: string
        tool_calls?: AiToolCall[]
        tool_call_id?: string
      }[]
      max_tokens?: number
      skip_reasoning?: boolean
      no_tools?: boolean
    },
    onEvent: Channel<StreamEvent>,
  ): Promise<void> {
    return invoke('ai_chat', { args, onEvent })
  },

  /** Stop the completion started with `requestId`, closing the upstream
   *  request. A no-op once that completion has finished. */
  async aiCancel(requestId: string): Promise<void> {
    return invoke('ai_cancel', { requestId })
  },

  /** Assess a link with its visible text, for the deceptive-text signal only
   *  the panel can see. Pure; never touches the network. */
  async aiAssessLink(url: string, anchorText: string | null): Promise<LinkAssessment> {
    return invoke('ai_assess_link', { url, anchorText })
  },

  /** Search the web for the assistant inside a hidden, isolated webview.
   *  Result URLs are the only ones `aiWebFetch` should then be offered. */
  async aiWebSearch(query: string): Promise<AiSearchResult[]> {
    return invoke('ai_web_search', { query })
  },

  /** Fetch one public web page's readable text for the assistant, up to
   *  `maxChars` characters (8000 unless research asks for more). */
  async aiWebFetch(url: string, maxChars?: number): Promise<AiFetchResponse> {
    return invoke('ai_web_fetch', { url, maxChars })
  },

  /** The calling window's workspace tabs, for the assistant. */
  async aiListTabs(): Promise<AiTab[]> {
    return invoke('ai_list_tabs')
  },

  /** Resolve a model's tab id within the window's workspace to a readable tab. */
  async aiResolveTab(tab: string): Promise<AiTabRead> {
    return invoke('ai_resolve_tab', { tab })
  },

  /** The window's workspace tabs a pending action names, for its approval card. */
  async aiPreviewTabs(tabs: string[]): Promise<AiTabRead[]> {
    return invoke('ai_preview_tabs', { tabs })
  },

  /** The URLs a pending `open_tabs` names, exactly as they would open. */
  async aiPreviewUrls(urls: string[]): Promise<string[]> {
    return invoke('ai_preview_urls', { urls })
  },

  /** Open approved web pages in the window's workspace; returns them redacted. */
  async aiOpenTabs(urls: string[]): Promise<string[]> {
    return invoke('ai_open_tabs', { urls })
  },

  /** Bring an approved tab of the window's workspace to the front. */
  async aiSwitchTab(tab: string): Promise<AiTabRead> {
    return invoke('ai_switch_tab', { tab })
  },

  /** Close approved tabs of the window's workspace; they stay reopenable. */
  async aiCloseTabs(tabs: string[]): Promise<AiTabRead[]> {
    return invoke('ai_close_tabs', { tabs })
  },

  /** Put approved tabs in the folder named `folder`, creating it when absent. */
  async aiGroupTabs(tabs: string[], folder: string): Promise<AiGrouped> {
    return invoke('ai_group_tabs', { tabs, folder })
  },

  /** Search the window's workspace history for the assistant. */
  async aiSearchHistory(query: string): Promise<AiHistoryHit[]> {
    return invoke('ai_search_history', { query })
  },

  /** Search the window's workspace bookmarks for the assistant. */
  async aiSearchBookmarks(query: string): Promise<AiBookmarkHit[]> {
    return invoke('ai_search_bookmarks', { query })
  },

  /** Ask a tab to extract its readable text; arrives as a `wis-page-text` event. */
  async requestPageText(id: TabId): Promise<void> {
    return invoke('request_page_text', { id })
  },

  // -- settings -------------------------------------------------------------

  async updateSettings(patch: UserSettingsPatch): Promise<UserSettings> {
    return invoke('update_settings', { patch })
  },

  /** Re-apply the saved keyboard shortcuts to the native menu on demand. */
  async applyShortcuts(): Promise<void> {
    return invoke('apply_shortcuts')
  },

  // -- privacy engine -------------------------------------------------------

  /**
   * Ask the privacy engine what it would do with `url` requested from
   * `sourceUrl`. This inspector is read-only.
   */
  async checkUrlPolicy(
    url: string,
    sourceUrl: string,
    requestType: RequestType,
  ): Promise<Decision> {
    return invoke('check_url_policy', {
      url,
      sourceUrl,
      requestType,
    })
  },

  /**
   * Resolve `hostname` via the configured DoH resolver. Returns IPv4 / IPv6
   * addresses as strings. Useful for verifying DoH connectivity from
   * devtools.
   */
  async resolveHostname(hostname: string): Promise<string[]> {
    return invoke('resolve_hostname', { hostname })
  },

  /**
   * Swap the OS-level window / dock icon for the given window. `"open"` is
   * the at-rest owl; `"closed"` is the eyes-closed variant for private or
   * reader contexts. Returns when the platform has accepted the new icon.
   */
  async setWindowIcon(windowLabel: string, variant: 'open' | 'closed'): Promise<void> {
    return invoke('set_window_icon', { windowLabel, variant })
  },

  /**
   * Open a new OS window showing an existing (free) workspace. One workspace
   * per window; the chrome bundle resolves its own workspace from the window
   * label. Returns the new window's label.
   */
  async newWindow(workspaceId: WorkspaceId): Promise<string> {
    return invoke('new_window', { workspaceId })
  },

  /**
   * Open `url` in a new window of its own workspace, created with its first
   * tab in one step. `private` makes that workspace private.
   */
  async openUrlInNewWindow(
    url: string,
    name: string,
    accent: AccentColor,
    isPrivate: boolean,
  ): Promise<string> {
    return invoke('open_url_in_new_window', { url, name, accent, private: isPrivate })
  },

  /** Persistent workspaces not currently shown by any window, for the New
   *  Window picker (one workspace per window). */
  async freeWorkspaces(): Promise<Workspace[]> {
    return invoke('free_workspaces')
  },

  /** Reopen the multi-window layout saved at the previous exit. Runs once per
   *  process; the main window calls it on boot. */
  async restoreSessionWindows(): Promise<void> {
    return invoke('restore_session_windows')
  },

  /**
   * Set the macOS Dock (application) icon. `'closed'` shows the private-mode
   * owl; `'open'` clears the override so the system restores the bundled icon.
   */
  async setDockIcon(variant: 'open' | 'closed'): Promise<void> {
    return invoke('set_dock_icon', { variant })
  },

  /**
   * Refresh the EasyPrivacy filter list from upstream and hot-swap it into
   * the running tracker engine. Returns the size of the new list in bytes.
   * Live tabs are re-attached with the new rules in the same call.
   */
  async refreshFilterLists(): Promise<string> {
    return invoke('refresh_filter_lists')
  },

  /** Start the element picker ("zapper") on a tab's webview. */
  async startElementPicker(id: TabId): Promise<void> {
    return invoke('start_element_picker', { id })
  },

  /** Import a `.user.js` file via the native open panel (null = cancelled). */
  async importUserscript(): Promise<Userscript | null> {
    return invoke('import_userscript')
  },

  /**
   * Find a string in the tab's webview. `backwards = false` searches
   * forward (Cmd+G); `backwards = true` searches backward (Cmd+Shift+G).
   * Match status is published asynchronously via the `wis-find-result`
   * Tauri event.
   */
  async tabFindString(
    id: TabId,
    query: string,
    backwards: boolean,
    caseSensitive: boolean,
  ): Promise<void> {
    return invoke('tab_find_string', { id, query, backwards, caseSensitive })
  },

  /** Clear the tab's find highlights. */
  async tabFindClear(id: TabId): Promise<void> {
    return invoke('tab_find_clear', { id })
  },

  /**
   * Promote a named webview to its window's first responder so a subsequent
   * DOM `.focus()` on its UI receives keystrokes even while a page webview
   * currently has focus. Pass `"main"` for the chrome, `"overlay-<name>"`
   * for an overlay, or a tab label.
   */
  async focusWebview(label: string): Promise<void> {
    return invoke('focus_webview', { label })
  },

  /**
   * Make the calling webview its window's first responder. Window-agnostic
   * (no label), so a chrome or overlay surface focuses itself on whichever OS
   * window it lives on.
   */
  async focusSelf(): Promise<void> {
    return invoke('focus_self')
  },

  /** Ask the screen reader to speak `text` (macOS; a no-op elsewhere). */
  async announce(text: string, urgent: boolean): Promise<void> {
    return invoke('announce', { text, urgent })
  },

  /**
   * Lazily create the named overlay webview (loads
   * `index.html?surface=<name>`). Idempotent. The overlay starts hidden
   * and must be revealed by `setOverlayBounds`.
   */
  async ensureOverlay(name: string): Promise<void> {
    return invoke('ensure_overlay', { name })
  },

  /** Position/resize the overlay and make it visible. */
  async setOverlayBounds(
    name: string,
    x: number,
    y: number,
    width: number,
    height: number,
  ): Promise<void> {
    return invoke('set_overlay_bounds', { name, x, y, width, height })
  },

  /** Move an already-shown overlay without resizing/re-showing it, for smooth
   *  per-frame entrance animation. */
  async setOverlayPosition(name: string, x: number, y: number): Promise<void> {
    return invoke('set_overlay_position', { name, x, y })
  },

  /** Position/resize the overlay while keeping it hidden, so a later show
   *  does not resize the webview mid-animation. */
  async sizeOverlay(
    name: string,
    x: number,
    y: number,
    width: number,
    height: number,
  ): Promise<void> {
    return invoke('size_overlay', { name, x, y, width, height })
  },

  /** Hide the overlay (kept around for the next show). */
  async hideOverlay(name: string): Promise<void> {
    return invoke('hide_overlay', { name })
  },

  /** The cursor in this window from its top-left, in CSS px; null off macOS, rejects when unreadable. */
  async cursorInWindow(): Promise<[number, number] | null> {
    return invoke('cursor_in_window')
  },

  /** Raise an already-visible overlay above its siblings (summon-over-peek). */
  async promoteOverlay(name: string): Promise<void> {
    return invoke('promote_overlay', { name })
  },

  // -- peek (Opt+click link preview) ----------------------------------------

  /**
   * Open (or replace) the isolated link-preview webview at the given rect and
   * return the link's safety assessment. The preview is incognito and routed
   * through the active workspace proxy.
   */
  async openPeek(args: {
    url: string
    anchorText: string | null
    x: number
    y: number
    width: number
    height: number
  }): Promise<LinkAssessment> {
    return invoke('open_peek', {
      url: args.url,
      anchorText: args.anchorText,
      x: args.x,
      y: args.y,
      width: args.width,
      height: args.height,
    })
  },

  /** Reposition/resize the preview webview. No-op if none is open. */
  async setPeekBounds(x: number, y: number, width: number, height: number): Promise<void> {
    return invoke('set_peek_bounds', { x, y, width, height })
  },

  /** Destroy the preview webview. */
  async closePeek(): Promise<void> {
    return invoke('close_peek')
  },

  /** History back in the peek preview. No-op without a live preview. */
  async peekGoBack(): Promise<void> {
    return invoke('peek_go_back')
  },

  /** History forward in the peek preview. No-op without a live preview. */
  async peekGoForward(): Promise<void> {
    return invoke('peek_go_forward')
  },

  /** Reload the peek preview. No-op without a live preview. */
  async peekReload(): Promise<void> {
    return invoke('peek_reload')
  },

  /** Toggle reader mode inside the isolated preview. */
  async peekSetReader(enabled: boolean): Promise<void> {
    return invoke('peek_set_reader', { enabled })
  },

  // -- navigation safety interstitial ---------------------------------------

  /**
   * Proceed past the navigation safety interstitial: remember the host for the
   * session and drive the tab to the URL.
   */
  async navGuardProceed(tabId: TabId, url: string, host: string): Promise<void> {
    return invoke('nav_guard_proceed', { tabId, url, host })
  },
  async resolveMediaPermission(
    requestId: number,
    granted: boolean,
    remember: boolean,
  ): Promise<void> {
    return invoke('resolve_media_permission', { requestId, granted, remember })
  },
  /** Resolve an open-in-app prompt; granted launches the OS-registered app. */
  async appLaunchDecide(requestId: number, granted: boolean, remember: boolean): Promise<void> {
    return invoke('app_launch_decide', { requestId, granted, remember })
  },

  /** Answers a site's sign-in prompt; `null` cancels it. */
  async httpAuthRespond(
    requestId: number,
    credentials: { username: string; password: string } | null,
  ): Promise<void> {
    return invoke('http_auth_respond', { requestId, credentials })
  },

  async pageDialogRespond(
    requestId: number,
    accepted: boolean,
    text: string | null,
    stopPage: boolean,
  ): Promise<void> {
    return invoke('page_dialog_respond', { requestId, accepted, text, stopPage })
  },

  // -- bookmarks (per-workspace, foldered) ----------------------------------

  async listBookmarkFolders(workspaceId: WorkspaceId): Promise<BookmarkFolder[]> {
    return invoke('list_bookmark_folders', { workspaceId })
  },

  async listBookmarks(workspaceId: WorkspaceId): Promise<Bookmark[]> {
    return invoke('list_bookmarks', { workspaceId })
  },

  async createBookmarkFolder(workspaceId: WorkspaceId, name: string): Promise<BookmarkFolder> {
    return invoke('create_bookmark_folder', { workspaceId, name })
  },

  async renameBookmarkFolder(id: number, name: string): Promise<void> {
    return invoke('rename_bookmark_folder', { id, name })
  },

  /** Reorder folders within a workspace: `ids` is the new order. */
  async reorderBookmarkFolders(ids: number[]): Promise<void> {
    return invoke('reorder_bookmark_folders', { ids })
  },

  async deleteBookmarkFolder(id: number): Promise<void> {
    return invoke('delete_bookmark_folder', { id })
  },

  async addBookmark(args: {
    workspaceId: WorkspaceId
    folderId: number | null
    url: string
    title: string
    faviconHash: string | null
    pinned: boolean
  }): Promise<Bookmark> {
    return invoke('add_bookmark', {
      workspaceId: args.workspaceId,
      folderId: args.folderId,
      url: args.url,
      title: args.title,
      faviconHash: args.faviconHash,
      pinned: args.pinned,
    })
  },

  async moveBookmark(id: number, folderId: number | null): Promise<void> {
    return invoke('move_bookmark', { id, folderId })
  },

  /** Pin or unpin a bookmark (independent of its folder). */
  async setBookmarkPinned(id: number, pinned: boolean): Promise<void> {
    return invoke('set_bookmark_pinned', { id, pinned })
  },

  /** Reorder the pinned quick-access row: `ids` is the new order. */
  async reorderPinnedBookmarks(ids: number[]): Promise<void> {
    return invoke('reorder_pinned_bookmarks', { ids })
  },

  /** Reorder bookmarks within a folder (or the unfiled list): `ids` = new order. */
  async reorderBookmarks(ids: number[]): Promise<void> {
    return invoke('reorder_bookmarks', { ids })
  },

  async deleteBookmark(id: number): Promise<void> {
    return invoke('delete_bookmark', { id })
  },

  /**
   * Export the workspace's bookmarks as a Netscape HTML file (the format
   * every browser imports) via a save panel. Resolves false on cancel.
   */
  async exportBookmarksHtml(workspaceId: WorkspaceId): Promise<boolean> {
    return invoke('export_bookmarks_html', { workspaceId })
  },

  /**
   * Pick a bookmarks HTML file (any browser's export) and import it into the
   * workspace: folders are reused or created, duplicates skipped. Null on
   * cancel.
   */
  async importBookmarksHtml(workspaceId: WorkspaceId): Promise<BookmarkImportStats | null> {
    return invoke('import_bookmarks_html', { workspaceId })
  },

  async listImportSources(): Promise<ImportSource[]> {
    return invoke('list_import_sources')
  },

  async importBrowserBookmarks(
    workspaceId: WorkspaceId,
    sourceId: string,
  ): Promise<BookmarkImportStats> {
    return invoke('import_browser_bookmarks', { workspaceId, sourceId })
  },

  async importBrowserHistory(workspaceId: WorkspaceId, sourceId: string): Promise<HistoryImportStats> {
    return invoke('import_browser_history', { workspaceId, sourceId })
  },

  // -- Extensions -------------------------------------------------------------

  /** Whether this platform can run extensions (macOS 15.4+). */
  async extensionsSupported(): Promise<boolean> {
    return invoke('extensions_supported')
  },

  /** Ask for a folder or `.zip` and return its review; `null` when cancelled. */
  async extensionChoose(): Promise<StagedExtension | null> {
    return invoke('extension_choose')
  },

  async extensionInstall(token: string): Promise<void> {
    return invoke('extension_install', { token })
  },

  async extensionDiscard(token: string): Promise<void> {
    return invoke('extension_discard', { token })
  },

  async extensionRemove(id: string): Promise<void> {
    return invoke('extension_remove', { id })
  },

  async extensionSetContainer(id: string, containerId: ContainerId, enabled: boolean): Promise<void> {
    return invoke('extension_set_container', { id, containerId, enabled })
  },

  async extensionSetPinned(id: string, pinned: boolean): Promise<void> {
    return invoke('extension_set_pinned', { id, pinned })
  },

  async extensionSetPrivate(id: string, allowed: boolean): Promise<void> {
    return invoke('extension_set_private', { id, allowed })
  },

  /** The actions of the extensions running in this window's workspace, for its active tab. */
  async extensionActions(): Promise<ExtensionAction[]> {
    return invoke('extension_actions')
  },

  /** Run an extension's action; its popup anchors to the button at this window rectangle. */
  async extensionRun(id: string, x: number, y: number, width: number, height: number): Promise<void> {
    return invoke('extension_run', { id, x, y, width, height })
  },

  async extensionOpenOptions(id: string): Promise<void> {
    return invoke('extension_open_options', { id })
  },

  async extensionAnswerPermission(request: number, allow: boolean): Promise<void> {
    return invoke('extension_answer_permission', { request, allow })
  },

  /** What an extension was allowed while running, in words. */
  async extensionGrantedAbilities(id: string): Promise<string[]> {
    return invoke('extension_granted_abilities', { id })
  },

  async extensionRevokeGranted(id: string): Promise<void> {
    return invoke('extension_revoke_granted', { id })
  },

  async extensionSetSiteAccess(id: string, access: SiteAccess): Promise<void> {
    return invoke('extension_set_site_access', { id, access })
  },

  async extensionSetSite(id: string, host: string, allowed: boolean): Promise<void> {
    return invoke('extension_set_site', { id, host, allowed })
  },

  /** What the extensions menu offers for the Chrome Web Store page in this window's active tab. */
  async extensionStoreOffer(): Promise<StoreOffer | null> {
    return invoke('extension_store_offer')
  },

  /** Take an extension's updates from a store listing, once its package proves to be the same extension. */
  async extensionLinkStore(id: string, storeId: string): Promise<Linked> {
    return invoke('extension_link_store', { id, storeId })
  },

  /** Remember that a store listing is not an extension's. */
  async extensionDeclineListing(id: string, storeId: string): Promise<void> {
    return invoke('extension_decline_listing', { id, storeId })
  },

  /** Download a Chrome Web Store extension over this window's workspace proxy and stage it for review. */
  async extensionStageFromStore(storeId: string): Promise<StagedExtension> {
    return invoke('extension_stage_from_store', { storeId })
  },

  /** Check every Chrome Web Store extension for an update now. */
  async extensionCheckUpdates(): Promise<UpdateSummary> {
    return invoke('extension_check_updates')
  },

  /** Install the update that waited for approval because it asks for more. */
  async extensionApproveUpdate(id: string): Promise<void> {
    return invoke('extension_approve_update', { id })
  },

  /** Allow or stop an extension on a host from this window; kept only for the session in a private workspace. */
  async extensionSetSiteHere(id: string, host: string, allowed: boolean): Promise<void> {
    return invoke('extension_set_site_here', { id, host, allowed })
  },

  /** 
   * Close an extension popup on screen; names the extension whose popup this click
   * found open or just closed.
   */
  async extensionDismissPopup(): Promise<string | null> {
    return invoke('extension_dismiss_popup')
  },

  /** Active time for local days `from..=to` (`YYYY-MM-DD`). */
  async usageSummary(from: string, to: string): Promise<UsageSummary> {
    return invoke('usage_summary', { from, to })
  },

  // -- favicons -------------------------------------------------------------

  /**
   * Return a `data:` URL for the cached favicon, or `null` when the
   * hash isn't in the cache. The hash is the SHA-256 prefix of the
   * page's canonical origin, same algorithm as
   * `favicons::favicon_origin_hash`.
   */
  async getFaviconDataUrl(hash: string): Promise<string | null> {
    return invoke('get_favicon_data_url', { hash })
  },

  /**
   * Compute the origin hash for an arbitrary URL. Used by NewTabPage
   * quicklinks.
   */
  async faviconOriginHash(url: string): Promise<string | null> {
    return invoke('favicon_origin_hash', { url })
  },

  /**
   * Fetch + cache the favicon for `url` if it isn't already cached.
   * Used to pre-warm the launchpad quicklink icons on first boot.
   * Returns the origin hash on success, or null on parse / network
   * failure. Cache-hit fast path is a no-op.
   */
  async prefetchFavicon(url: string): Promise<string | null> {
    return invoke('prefetch_favicon', { url })
  },
} as const

export type Commands = typeof commands
