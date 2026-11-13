import { useEffect, useId, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'

import { commands } from '@/bindings/commands'
import type { Container } from '@/bindings/types'
import { Segmented } from '@/components/controls'
import { cx } from '@/lib/cx'
import { errorMessage } from '@/lib/errors'
import { ProbeBadge, type ProbeStatus } from '@/features/network/ProbeBadge'
import {
  DEFAULT_SOCKS5_PORT,
  proxyHostProblem,
  proxyPortProblem,
  upstreamMode,
  type UpstreamMode,
} from '@/features/network/upstream'
import { BROWSER_STATE_KEY } from '@/hooks/useBrowserState'

/** How often an active upstream is re-checked while its row is open. */
const PROBE_INTERVAL_MS = 30_000

const ROUTE_OPTIONS = [
  { value: 'off' as const, label: 'Direct' },
  { value: 'tor' as const, label: 'Tor' },
  { value: 'socks5' as const, label: 'SOCKS5' },
] satisfies ReadonlyArray<{ value: UpstreamMode; label: string }>

/** A container's route: direct, Tor or a SOCKS5 proxy, and whether it connects. */
export function ContainerRoute({ container }: { container: Container }) {
  const qc = useQueryClient()
  const current = container.upstream_proxy ?? null
  const upstreamKey = JSON.stringify(current)
  const mode = upstreamMode(current)
  const [status, setStatus] = useState<ProbeStatus>({ kind: 'idle' })
  /** Shows the host and port fields before anything is stored. */
  const [manualOpen, setManualOpen] = useState(mode === 'socks5')
  const [hostDraft, setHostDraft] = useState(
    current?.kind === 'socks5' ? current.host : '127.0.0.1',
  )
  const [portDraft, setPortDraft] = useState(
    String(current?.kind === 'socks5' ? current.port : DEFAULT_SOCKS5_PORT),
  )
  const [torAvailable, setTorAvailable] = useState(true)
  /** A refused route, kept apart from the probe so it is not overwritten. */
  const [applyError, setApplyError] = useState<string | null>(null)
  /** Bumped to check the connection again at once. */
  const [recheck, setRecheck] = useState(0)
  const problemId = useId()

  useEffect(() => {
    setManualOpen(mode === 'socks5')
    if (current?.kind === 'socks5') {
      setHostDraft(current.host)
      setPortDraft(String(current.port))
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [upstreamKey])

  useEffect(() => {
    void commands.torAvailable().then(setTorAvailable, () => setTorAvailable(false))
  }, [])

  useEffect(() => {
    let cancelled = false
    if (!current) {
      setStatus({ kind: 'idle' })
      return
    }
    setStatus({ kind: 'connecting' })
    let inFlight = false
    const probe = () => {
      if (inFlight) return
      inFlight = true
      void commands
        .testUpstream(current)
        .then(
          () => {
            if (!cancelled) setStatus({ kind: 'ok' })
          },
          (e: unknown) => {
            if (!cancelled) setStatus({ kind: 'fail', msg: errorMessage(e) })
          },
        )
        .finally(() => {
          inFlight = false
        })
    }
    probe()
    const timer = window.setInterval(probe, PROBE_INTERVAL_MS)
    return () => {
      cancelled = true
      window.clearInterval(timer)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [upstreamKey, recheck])

  const apply = (next: Container['upstream_proxy']) => {
    if (JSON.stringify(next ?? null) === upstreamKey) return
    setApplyError(null)
    if (next !== null) setStatus({ kind: 'connecting' }) // optimistic
    void commands
      .setContainerUpstream(container.id, next)
      .then(
        () => {
          if (next === null) setStatus({ kind: 'idle' })
        },
        (e: unknown) => {
          setApplyError(errorMessage(e))
          setRecheck((n) => n + 1)
        },
      )
      .finally(() => qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }))
  }

  const chooseRoute = (next: UpstreamMode) => {
    setManualOpen(next === 'socks5')
    if (next !== 'socks5') apply(next === 'tor' ? { kind: 'tor' } : null)
  }
  const showManual = manualOpen || mode === 'socks5'
  /** SOCKS5 is selected but nothing routes through it yet. */
  const unapplied = showManual && mode !== 'socks5'

  const hostProblem = proxyHostProblem(hostDraft)
  const portProblem = proxyPortProblem(portDraft)
  const manualProblem = hostProblem ?? portProblem
  const applyManual = () => {
    if (manualProblem !== null) return
    apply({ kind: 'socks5', host: hostDraft.trim(), port: Number.parseInt(portDraft, 10) })
  }

  return (
    <>
      <div className="row kb-ctr-row">
        <div className="l">
          <span>Route</span>
          <span className={cx({ 'is-error': applyError !== null })}>
            {applyError !== null
              ? applyError
              : unapplied
                ? `Not applied yet: this container still routes ${
                    mode === 'tor' ? 'through Tor' : 'directly'
                  }.`
                : mode === 'tor'
                  ? 'Through the built-in Tor network. The first connection bootstraps and can take a few seconds. Lockdown Mode hardens it further.'
                  : mode === 'socks5'
                    ? 'Through the SOCKS5 proxy below, which resolves its own DNS.'
                    : torAvailable
                      ? 'Straight out, with no proxy in between.'
                      : 'Straight out. Built-in Tor is not included in this build.'}
          </span>
        </div>
        <Segmented
          value={showManual ? 'socks5' : mode}
          onChange={chooseRoute}
          options={ROUTE_OPTIONS.filter((o) => o.value !== 'tor' || torAvailable)}
          ariaLabel={`Route of ${container.name}`}
        />
      </div>
      {showManual && (
        <div className="row kb-ctr-row">
          <div className="l">
            <span>SOCKS5 proxy</span>
            <span
              id={problemId}
              aria-live="polite"
              className={cx({ 'is-error': manualProblem !== null })}
            >
              {manualProblem ?? 'The host and port of a proxy running on your machine or network.'}
            </span>
          </div>
          <div className="kb-shortcut-add">
            <input
              type="text"
              className="kb-text-input"
              placeholder="127.0.0.1"
              value={hostDraft}
              aria-invalid={hostProblem !== null}
              aria-describedby={problemId}
              onChange={(e) => setHostDraft(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') applyManual()
              }}
              aria-label="SOCKS5 proxy host"
            />
            <input
              type="text"
              inputMode="numeric"
              className="kb-text-input kb-port-input"
              placeholder={String(DEFAULT_SOCKS5_PORT)}
              value={portDraft}
              aria-invalid={portProblem !== null}
              aria-describedby={problemId}
              onChange={(e) => setPortDraft(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') applyManual()
              }}
              aria-label="SOCKS5 proxy port"
            />
            <button
              type="button"
              className="kb-btn is-primary"
              onClick={applyManual}
              disabled={manualProblem !== null}
              aria-describedby={problemId}
            >
              Apply
            </button>
          </div>
        </div>
      )}
      {current && (
        <div className="row kb-ctr-row">
          <div className="l">
            <span>Connection</span>
            <span className={cx({ 'is-error': status.kind === 'fail' })}>
              {status.kind === 'fail'
                ? status.msg
                : mode === 'tor'
                  ? 'Status of the Tor connection for this container.'
                  : 'Whether the proxy answers and speaks SOCKS5.'}
            </span>
          </div>
          <ProbeBadge status={status} />
        </div>
      )}
    </>
  )
}
