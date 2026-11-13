import { useEffect, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'

import { commands } from '@/bindings/commands'
import type { Container, Workspace } from '@/bindings/types'
import { routeAsk } from '@/features/network/upstream'
import { askConfirm } from '@/lib/confirm'
import { cx } from '@/lib/cx'
import { BROWSER_STATE_KEY } from '@/hooks/useBrowserState'

interface VpnToggleProps {
  workspace: Workspace | null
  container: Container | null
  sharing: Workspace[]
}

type Phase = 'idle' | 'connecting' | 'connected' | 'error'

/**
 * One-tap VPN toggle for the active workspace, above the settings cog. "On"
 * routes the workspace through Tor (built-in Arti when compiled in, otherwise a
 * local Tor daemon); "off" is direct.
 *
 * The icon only lights up (accent) once the connection is verified via a
 * probe; while it's being set up it shows a spinner, and a failed connection is
 * shown distinctly rather than lit.
 */
export function VpnToggle({ workspace, container, sharing }: VpnToggleProps) {
  const qc = useQueryClient()

  const current = container?.upstream_proxy ?? null
  const enabled = current != null
  const upstreamKey = JSON.stringify(current)
  const latestKeyRef = useRef(upstreamKey)
  latestKeyRef.current = upstreamKey
  const manual = current?.kind === 'socks5'
  const [torAvailable, setTorAvailable] = useState(true)

  useEffect(() => {
    void commands.torAvailable().then(setTorAvailable, () => setTorAvailable(false))
  }, [])

  const [phase, setPhase] = useState<Phase>(enabled ? 'connecting' : 'idle')

  // Authoritative state: whenever the persisted upstream changes,
  // probe to confirm the connection actually works before lighting the icon.
  useEffect(() => {
    let cancelled = false
    if (!current) {
      setPhase('idle')
      return
    }
    setPhase('connecting')
    commands.testUpstream(current).then(
      () => {
        if (!cancelled) setPhase('connected')
      },
      () => {
        if (!cancelled) setPhase('error')
      },
    )
    return () => {
      cancelled = true
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [upstreamKey])

  if (!workspace || !container) return null

  const onClick = async () => {
    if (manual || !torAvailable) return
    const next = enabled ? null : { kind: 'tor' as const }
    const ask = routeAsk(sharing, next)
    if (ask && !(await askConfirm(ask))) return
    if (latestKeyRef.current !== upstreamKey) return
    setPhase(enabled ? 'idle' : 'connecting') // optimistic; the effect reconfirms
    void commands
      .setContainerUpstream(container.id, next)
      .catch(() => setPhase('error'))
      .finally(() => qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }))
  }

  const connecting = phase === 'connecting'
  const connected = phase === 'connected'
  const errored = phase === 'error'

  const label = manual
    ? 'This workspace routes through a SOCKS5 proxy — change it in Settings'
    : !torAvailable
      ? 'Built-in Tor is not included in this build'
      : connecting
        ? 'Setting up VPN…'
        : connected
          ? 'VPN connected — click to disconnect'
          : errored
            ? 'VPN couldn’t connect — click to turn off'
            : 'VPN off — click to connect'

  const titled = `${label} (${container.name} container)`
  const stateClasses = { 'is-on': connected, 'is-connecting': connecting, 'is-error': errored }
  const className = cx('kb-circle-btn', 'kb-rail-vpn', stateClasses)

  return (
    <button
      type="button"
      className={className}
      aria-label={titled}
      aria-pressed={connected}
      title={titled}
      disabled={connecting || manual || !torAvailable}
      onClick={() => void onClick()}
    >
      {connecting ? <span className="kb-vpn-spinner" aria-hidden /> : <ShieldIcon on={connected} />}
    </button>
  )
}

function ShieldIcon({ on }: { on: boolean }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.9}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      <path d="M12 3 5 6v5c0 4.2 2.8 7.6 7 9 4.2-1.4 7-4.8 7-9V6l-7-3Z" />
      {on && <path d="m9 12 2 2 4-4" />}
    </svg>
  )
}
