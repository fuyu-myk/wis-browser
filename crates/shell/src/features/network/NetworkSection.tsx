import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'

import { commands } from '@/bindings/commands'
import { errorMessage } from '@/lib/errors'
import type { Container, UserSettings, Workspace } from '@/bindings/types'
import { Segmented } from '@/components/controls'
import { dohProviderFor, DOH_PROVIDERS, type DohProviderId } from '@/features/network/doh'
import { ProbeBadge, type ProbeStatus } from '@/features/network/ProbeBadge'
import { upstreamMode } from '@/features/network/upstream'
import { ContainerPointer } from '@/features/workspaces/components/ContainerPointer'
import { BROWSER_STATE_KEY } from '@/hooks/useBrowserState'
import { SettingsGroup } from '@/components/SettingsGroup'

interface NetworkSectionProps {
  /** The current workspace's container, which holds its route. */
  container: Container | undefined
  sharing: Workspace[]
  settings: UserSettings
}

export function NetworkSection({ container, sharing, settings }: NetworkSectionProps) {
  const qc = useQueryClient()
  /** Result of the lookup made right after a provider change. */
  const [dns, setDns] = useState<ProbeStatus>({ kind: 'idle' })
  const mode = upstreamMode(container?.upstream_proxy ?? null)

  const provider = dohProviderFor(settings.doh_resolver)
  // Both upstreams resolve for themselves.
  const dnsNote =
    mode === 'tor'
      ? 'This workspace routes through Tor, which resolves at its exit, so this provider is not used here.'
      : mode === 'socks5'
        ? 'This workspace routes through a SOCKS5 proxy, which resolves for itself, so this provider is not used here.'
        : DOH_PROVIDERS.find((p) => p.id === provider)?.note

  const chooseProvider = (id: DohProviderId) => {
    const next = DOH_PROVIDERS.find((p) => p.id === id)
    if (!next || id === provider) return
    setDns({ kind: 'connecting' })
    void commands
      .updateSettings({ doh_resolver: next.url })
      .then(() => commands.resolveHostname('example.com'))
      .then(
        () => setDns({ kind: 'ok' }),
        (e: unknown) => setDns({ kind: 'fail', msg: errorMessage(e) }),
      )
      .finally(() => qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }))
  }

  return (
    <section id="network" className="sec">
      <h2 className="sec-h">Network</h2>
      <SettingsGroup caption="Route">
        {container && <ContainerPointer container={container} sharing={sharing} aspect="network" />}
      </SettingsGroup>
      <SettingsGroup caption="DNS">
        <div className="row">
          <div className="l">
            <span>Encrypted DNS</span>
            <span>
              {dnsNote}
            </span>
          </div>
          <Segmented
            value={provider}
            onChange={chooseProvider}
            options={DOH_PROVIDERS.map((p) => ({ value: p.id, label: p.label }))}
            ariaLabel="Encrypted DNS provider"
          />
        </div>
        {dns.kind !== 'idle' && (
          <div className="row">
            <div className="l">
              <span>Lookup test</span>
              <span>
                {dns.kind === 'fail'
                  ? 'This provider did not answer. Pages will not load until you pick one that does.'
                  : 'A test lookup through the provider you picked.'}
              </span>
            </div>
            <ProbeBadge status={dns} />
          </div>
        )}
      </SettingsGroup>
    </section>
  )
}
