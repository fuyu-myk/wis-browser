/**
 * Choices the clear-data dialog offers: how far back a wipe reaches, and which
 * slices of site data it takes.
 */

import type { BrowserState, ContainerId, SiteDataKind, WorkspaceId } from '@/bindings/types'
import { containerOf, sharingWith, workspaceNames } from '@/features/workspaces/lib/containers'

/** History is per workspace; site data is per container. */
export type ClearScope = 'workspace' | 'all'

export type ClearRange = 'hour' | 'day' | 'week' | 'all'

export const CLEAR_RANGES: ReadonlyArray<{ value: ClearRange; label: string }> = [
  { value: 'hour', label: '1 hour' },
  { value: 'day', label: '24 hours' },
  { value: 'week', label: '7 days' },
  { value: 'all', label: 'All time' },
]

const RANGE_SECONDS: Record<Exclude<ClearRange, 'all'>, number> = {
  hour: 60 * 60,
  day: 24 * 60 * 60,
  week: 7 * 24 * 60 * 60,
}

/** The unix second a clear of `range` reaches back to, or null for all time. */
export function clearSince(range: ClearRange, nowMs: number = Date.now()): number | null {
  if (range === 'all') return null
  return Math.floor(nowMs / 1000) - RANGE_SECONDS[range]
}

export const ALL_SITE_DATA_KINDS: ReadonlyArray<SiteDataKind> = ['cookies', 'cache', 'storage']

export const SITE_DATA_KIND_ROWS: ReadonlyArray<{
  kind: SiteDataKind
  label: string
  hint: string
}> = [
  { kind: 'cookies', label: 'Cookies', hint: 'Signs you out of sites' },
  { kind: 'cache', label: 'Cached files', hint: 'Pages and images kept for faster loading' },
  { kind: 'storage', label: 'Site storage', hint: 'Local storage, databases and service workers' },
]

type Linked = Pick<BrowserState, 'workspaces' | 'containers'> | undefined

/** The containers whose site data a clear of `scope` reaches. */
export function siteDataTargets(
  state: Linked,
  scope: ClearScope,
  workspaceId: WorkspaceId | null | undefined,
): ContainerId[] {
  if (!state) return []
  if (scope === 'all') return state.containers.map((c) => c.id)
  const container = containerOf(state, workspaceId)
  return container ? [container.id] : []
}

/** Names the container a clear of `scope` takes site data from. */
export function siteDataNote(
  state: Linked,
  scope: ClearScope,
  workspaceId: WorkspaceId | null | undefined,
): string | null {
  if (scope === 'all') return 'Site data is cleared from every container.'
  const container = containerOf(state, workspaceId)
  if (!container) return null
  if (container.kind === 'private') return 'Site data is cleared from this private workspace.'
  const named = `Site data is cleared from the ${container.name} container`
  const others = sharingWith(state, workspaceId)
  if (others.length === 0) return `${named}.`
  const verb = others.length === 1 ? 'uses' : 'use'
  return `${named}, which ${workspaceNames(others)} also ${verb}.`
}
