import type { BrowserState, Container, WorkspaceId } from '@/bindings/types'

/** The container a workspace's pages run in. */
export function containerOf(
  state: Pick<BrowserState, 'workspaces' | 'containers'> | undefined,
  workspaceId: WorkspaceId | null | undefined,
): Container | undefined {
  const workspace = state?.workspaces.find((w) => w.id === workspaceId)
  return workspace && state?.containers.find((c) => c.id === workspace.container_id)
}

/** The containers a regular workspace can link to. */
export function linkableContainers(
  state: Pick<BrowserState, 'containers'> | undefined,
): Container[] {
  return state?.containers.filter((c) => c.kind !== 'private') ?? []
}
