/**
 * Inline checks for a typed upstream proxy, mirroring
 * `wis_core::UpstreamProxy::validate`, which stays the boundary that actually
 * refuses. These exist so the settings row can say what is wrong before the
 * round trip, not to be trusted in its place.
 */

import type { UpstreamProxy, Workspace } from '@/bindings/types'
import { routePhrase } from '@/features/workspaces/lib/containers'

/** How a workspace reaches the network. */
export type UpstreamMode = 'off' | 'tor' | 'socks5'

export const DEFAULT_SOCKS5_PORT = 9050

export function upstreamMode(upstream: UpstreamProxy | null): UpstreamMode {
  if (upstream === null) return 'off'
  return upstream.kind === 'tor' ? 'tor' : 'socks5'
}

/** Why `host` cannot be a proxy host, or null when it can. */
export function proxyHostProblem(host: string): string | null {
  if (/\p{Cf}/u.test(host)) return 'That host has hidden characters.'
  const value = host.trim()
  if (value === '') return 'Enter the proxy host.'
  // Measure in UTF-8 bytes.
  if (new TextEncoder().encode(value).length > 253) return 'That host is too long.'
  if (/[\s/@?#]/.test(value) || value.includes('://')) {
    return 'Enter a host and port only, with no scheme, credentials or path.'
  }
  const inner = /^\[(.*)\]$/.exec(value)?.[1]
  const bare = inner !== undefined && inner.includes(':') ? inner : value
  const bracketed = bare.includes(':') ? `[${bare}]` : bare
  // A special scheme, so the host gets the domain rules `url::Host::parse`
  // applies. Those treat a backslash as the end of the host.
  if (value.includes('\\')) return 'That host is not valid.'
  try {
    if (new URL(`http://${bracketed}`).pathname !== '/') return 'That host is not valid.'
  } catch {
    return 'That host is not valid.'
  }
  return null
}

/** Why `port` cannot be a proxy port, or null when it can. */
export function proxyPortProblem(port: string): string | null {
  const value = port.trim()
  if (value === '') return 'Enter the proxy port.'
  if (!/^\d+$/.test(value)) return 'The port must be a number.'
  const parsed = Number.parseInt(value, 10)
  if (parsed < 1 || parsed > 65535) return 'The port must be between 1 and 65535.'
  return null
}

/** What to ask before a route change reaches other workspaces. */
export interface RouteAsk {
  title: string
  message: string
  confirmLabel: string
}

/** The question to ask before `next` becomes the route of a container the
 *  `others` share, or null when no other workspace uses it. */
export function routeAsk(
  others: ReadonlyArray<Pick<Workspace, 'name'>>,
  next: UpstreamProxy | null,
): RouteAsk | null {
  if (others.length === 0) return null
  const mode = upstreamMode(next)
  const how = routePhrase(next)
  const names = new Intl.ListFormat('en-GB', { type: 'conjunction' }).format(
    others.map((w) => `\u201c${w.name}\u201d`),
  )
  const sharers =
    others.length === 1 ? `The workspace ${names} shares` : `The workspaces ${names} share`
  return {
    title: `Route this container ${how}?`,
    message: `${sharers} the same container as this workspace. Routing this container ${how} will apply to all workspaces sharing this container.`,
    confirmLabel: mode === 'socks5' ? 'Route through SOCKS5' : `Route ${how}`,
  }
}
