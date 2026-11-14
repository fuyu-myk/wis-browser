import type {
  BrowserState,
  Container,
  ContainerId,
  PrivacyMode,
  UpstreamProxy,
  Workspace,
  WorkspaceId,
} from '@/bindings/types'

/** DOM event: open a container's row in Settings > Containers. */
export const OPEN_CONTAINER_EVENT = 'wis-open-container'

/** Opens the container's row in Settings > Containers, scrolling to it. */
export function openContainer(id: ContainerId): void {
  window.dispatchEvent(new CustomEvent<ContainerId>(OPEN_CONTAINER_EVENT, { detail: id }))
}

export const PRIVACY_OPTIONS = [
  { value: 'strict' as const, label: 'Strict' },
  { value: 'balanced' as const, label: 'Balanced' },
  { value: 'permissive' as const, label: 'Permissive' },
] satisfies ReadonlyArray<{ value: PrivacyMode; label: string }>

export const PRIVACY_DESCRIPTIONS: Record<PrivacyMode, string> = {
  strict: 'HTTPS-only, all third-party and trackers blocked, DoH required',
  balanced: 'HTTPS-first, third-party cookies and trackers blocked',
  permissive: 'Minimal automatic blocking: site-by-site control',
}

export const workspaceNames = (workspaces: ReadonlyArray<Pick<Workspace, 'name'>>): string =>
  new Intl.ListFormat('en-GB', { type: 'conjunction' }).format(workspaces.map((w) => w.name))

/** The container a workspace's pages run in. */
export function containerOf(
  state: Pick<BrowserState, 'workspaces' | 'containers'> | undefined,
  workspaceId: WorkspaceId | null | undefined,
): Container | undefined {
  const workspace = state?.workspaces.find((w) => w.id === workspaceId)
  return workspace && state?.containers.find((c) => c.id === workspace.container_id)
}

/** Whether a workspace runs in a private container. */
export function isPrivate(
  state: Pick<BrowserState, 'workspaces' | 'containers'> | undefined,
  workspaceId: WorkspaceId | null | undefined,
): boolean {
  return containerOf(state, workspaceId)?.kind === 'private'
}

/** The containers a regular workspace can link to. */
export function linkableContainers(
  state: Pick<BrowserState, 'containers'> | undefined,
): Container[] {
  return state?.containers.filter((c) => c.kind !== 'private') ?? []
}

/** The other workspaces linked to a workspace's container. */
export function sharingWith(
  state: Pick<BrowserState, 'workspaces'> | undefined,
  workspaceId: WorkspaceId | null | undefined,
): Workspace[] {
  const workspace = state?.workspaces.find((w) => w.id === workspaceId)
  if (!workspace || !state) return []
  return state.workspaces.filter(
    (w) => w.id !== workspace.id && w.container_id === workspace.container_id,
  )
}

/** The saved container only this workspace uses, which deleting it can take along. */
export function containerOnlyFor(
  state: Pick<BrowserState, 'workspaces' | 'containers'> | undefined,
  workspaceId: WorkspaceId | null | undefined,
): Container | undefined {
  const container = containerOf(state, workspaceId)
  if (container?.kind !== 'regular' || sharingWith(state, workspaceId).length > 0) return undefined
  return container
}

/** A container in Settings, with the workspaces linked to it. */
export interface ContainerEntry {
  container: Container
  users: Workspace[]
}

const KIND_ORDER: Record<Container['kind'], number> = { global: 0, regular: 1, private: 2 }

/** 
 * Settings' list: Global, then the saved containers in their order, then
 * private ones, each with the workspaces that use it.
 */
export function containerEntries(
  state: Pick<BrowserState, 'workspaces' | 'containers'> | undefined,
): ContainerEntry[] {
  if (!state) return []
  return [...state.containers]
    .sort((a, b) => KIND_ORDER[a.kind] - KIND_ORDER[b.kind])
    .map((container) => ({
      container,
      users: state.workspaces.filter((w) => w.container_id === container.id),
    }))
}

export function usersLine(users: ReadonlyArray<Pick<Workspace, 'name'>>): string {
  return users.length === 0 ? 'No workspace uses it' : `Used by ${workspaceNames(users)}`
}

export function routePhrase(proxy: UpstreamProxy | null): string {
  if (proxy?.kind === 'tor') return 'through Tor'
  if (proxy?.kind === 'socks5') return 'through a SOCKS5 proxy'
  return 'directly'
}

export function containerPointer(
  container: Container,
  others: ReadonlyArray<Pick<Workspace, 'name'>>,
  aspect: 'protection' | 'network',
): string {
  const named =
    others.length > 0 ? `${container.name}, shared with ${workspaceNames(others)}` : container.name
  if (aspect === 'protection') {
    const mode = PRIVACY_OPTIONS.find((o) => o.value === container.privacy_mode)?.label
    return `${named}. ${mode} protection.`
  }
  const lockdown = container.lockdown ? ', with Lockdown Mode on' : ''
  return `${named}. Routes ${routePhrase(container.upstream_proxy)}${lockdown}.`
}

export function containerOption(container: Pick<Container, 'name' | 'kind'>): string {
  return container.kind === 'private' ? `${container.name} (private)` : container.name
}

export function containerMarks(container: Container): string[] {
  const route = container.upstream_proxy?.kind
  const marks: Array<string | false> = [
    container.kind === 'private' && 'Private',
    route === 'tor' && 'Tor',
    route === 'socks5' && 'SOCKS5',
    container.lockdown && 'Lockdown',
  ]
  return marks.filter((mark): mark is string => mark !== false)
}

export function removalMessage(users: ReadonlyArray<Pick<Workspace, 'name'>>): string {
  if (users.length === 0) return 'Its logins and site data are deleted.'
  const verb = users.length === 1 ? 'moves' : 'move'
  const moved = `${workspaceNames(users)} ${verb} to Global.`
  return `${moved} The container’s logins and site data are deleted.`
}
