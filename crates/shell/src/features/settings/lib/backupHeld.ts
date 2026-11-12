import type { Held, LinkRoute, UserSettingsPatch } from '@/bindings/types'
import { withImportedRoutes } from '@/features/site/lib/linkRoutes'

/** The settings patch a restore held back, its link routes joined to `currentRoutes`. */
export function heldPatch(held: Held, currentRoutes: ReadonlyArray<LinkRoute>): UserSettingsPatch {
  const { link_routes: routes, ...rest } = held.settings
  return routes ? { ...rest, link_routes: withImportedRoutes(currentRoutes, routes) } : rest
}
