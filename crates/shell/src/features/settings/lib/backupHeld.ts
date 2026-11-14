import type {
  ContainerId,
  Held,
  LinkRoute,
  PrivacyMode,
  UpstreamProxy,
  UserSettingsPatch,
} from '@/bindings/types'
import { withImportedRoutes } from '@/features/site/lib/linkRoutes'

/** The settings patch a restore held back, its link routes joined to `currentRoutes`. */
export function heldPatch(held: Held, currentRoutes: ReadonlyArray<LinkRoute>): UserSettingsPatch {
  const { link_routes: routes, ...rest } = held.settings
  return routes ? { ...rest, link_routes: withImportedRoutes(currentRoutes, routes) } : rest
}

/** The container commands a held restore calls. */
export interface ContainerSetters {
  setContainerUpstream(id: ContainerId, upstream: UpstreamProxy | null): Promise<unknown>
  setContainerPrivacyMode(id: ContainerId, mode: PrivacyMode): Promise<unknown>
  setContainerLockdown(id: ContainerId, enabled: boolean): Promise<unknown>
}

/** 
 * Gives each held container the backup's route, protection and Lockdown Mode,
 * counting the containers that could not take them.
 */
export async function restoreContainers(
  held: Held,
  set: ContainerSetters,
): Promise<{ missed: number; failure: unknown }> {
  let missed = 0
  let failure: unknown = null
  for (const container of held.containers) {
    try {
      if (container.upstream !== undefined) {
        await set.setContainerUpstream(container.id, container.upstream)
      }
      if (container.privacy_mode) {
        await set.setContainerPrivacyMode(container.id, container.privacy_mode)
      }
      if (typeof container.lockdown === 'boolean') {
        await set.setContainerLockdown(container.id, container.lockdown)
      }
    } catch (error: unknown) {
      missed += 1
      failure ??= error
    }
  }
  return { missed, failure }
}
