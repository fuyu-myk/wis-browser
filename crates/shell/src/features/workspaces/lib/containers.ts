import type { BrowserState, Container, Workspace, WorkspaceId } from '@/bindings/types'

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
