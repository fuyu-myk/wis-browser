import { useId, useMemo, useState } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { commands } from '@/bindings/commands'
import { ALL_SITE_DATA_KINDS } from '@/features/privacy/lib/clearData'
import {
  containerEntries,
  containerOf,
  containerOption,
  usersLine,
  type ContainerEntry,
} from '@/features/workspaces/lib/containers'
import type { BrowserState, ContainerId, WorkspaceId } from '@/bindings/types'
import { cx } from '@/lib/cx'
import { isFeatureUnavailableHere } from '@/lib/platformSupport'
import { SearchIcon, XIcon } from '@/lib/icons'
import { ConfirmDialog } from '@/components/ConfirmDialog'
import { SettingsGroup } from '@/components/SettingsGroup'

const SITE_DATA_KEY = ['site-data'] as const
const SITE_DATA_UNAVAILABLE = isFeatureUnavailableHere('site_data')

interface SiteDataSectionProps {
  state: BrowserState | undefined
  workspaceId: WorkspaceId | null
}

/**
 * Settings → Site data: the domains that have stored cookies/cache/local
 * storage in a container (the active workspace's unless another is picked),
 * with per-domain delete and a confirmed clear-all.
 */
export function SiteDataSection({ state, workspaceId }: SiteDataSectionProps) {
  const qc = useQueryClient()
  const [picked, setPicked] = useState<ContainerId | null>(null)
  const [search, setSearch] = useState('')
  const [confirming, setConfirming] = useState<ContainerEntry | null>(null)
  const [hovered, setHovered] = useState<string | null>(null)
  const [hoveredDel, setHoveredDel] = useState<string | null>(null)

  const containers = containerEntries(state)
  const current = containerOf(state, workspaceId)?.id
  const chosen =
    containers.find((e) => e.container.id === picked) ??
    containers.find((e) => e.container.id === current) ??
    containers[0]
  const containerId = chosen?.container.id ?? null
  const labelId = useId()
  const usersId = useId()

  const { data: entries = [], isLoading } = useQuery({
    queryKey: [...SITE_DATA_KEY, containerId],
    queryFn: () => (containerId ? commands.listSiteData(containerId) : Promise.resolve([])),
    enabled: containerId != null && !SITE_DATA_UNAVAILABLE,
    staleTime: 0,
    refetchOnMount: 'always',
  })

  const refresh = () => qc.invalidateQueries({ queryKey: SITE_DATA_KEY })

  const deleteOne = useMutation({
    mutationFn: (domain: string) =>
      containerId ? commands.deleteSiteData(containerId, domain) : Promise.resolve(),
    onSuccess: refresh,
  })
  const clearAll = useMutation({
    mutationFn: (id: ContainerId) => commands.clearSiteData(id, ALL_SITE_DATA_KINDS),
    onSuccess: refresh,
  })

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase()
    if (!q) return entries
    return entries.filter((e) => e.domain.toLowerCase().includes(q))
  }, [entries, search])

  if (SITE_DATA_UNAVAILABLE) {
    return (
      <section id="sitedata" className="sec">
        <h2 className="sec-h">Site data</h2>
        <p className="kb-vault-msg">
          Per-site data management is not available on Linux yet.
        </p>
      </section>
    )
  }

  return (
    <section id="sitedata" className="sec">
      <h2 className="sec-h">Site data</h2>
      <SettingsGroup>
        <div className="row">
          <div className="l">
            <span id={labelId}>Container</span>
            <span id={usersId}>{chosen ? usersLine(chosen.users) : ''}</span>
          </div>
          <span className="kb-select">
            <select
              value={containerId ?? ''}
              onChange={(e) => {
                setPicked(e.currentTarget.value as ContainerId)
                setSearch('')
              }}
              disabled={containers.length === 0}
              aria-labelledby={labelId}
              aria-describedby={usersId}
            >
              {containers.map(({ container }) => (
                <option key={container.id} value={container.id}>
                  {containerOption(container)}
                </option>
              ))}
            </select>
          </span>
        </div>
        <div className="row">
          <div className="l">
            <span>Stored data</span>
            <span>Cookies, cache and local storage kept by sites in this container.</span>
          </div>
          <button
            type="button"
            className="kb-btn is-danger"
            onClick={() => setConfirming(chosen ?? null)}
            disabled={!containerId || entries.length === 0 || clearAll.isPending}
          >
            Clear all
          </button>
        </div>

        <div className="kb-sitedata-panel">
          <div className="kb-sitedata-search">
            <SearchIcon />
            <input
              type="text"
              placeholder="Search sites"
              aria-label="Search sites"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              spellCheck={false}
            />
          </div>

          {isLoading ? (
            <p className="kb-sitedata-empty">Loading…</p>
          ) : filtered.length === 0 ? (
            <p className="kb-sitedata-empty">
              {entries.length === 0 ? 'No stored site data.' : 'No matching sites.'}
            </p>
          ) : (
            <ul
              className="kb-sitedata-list"
              onMouseOver={(e) => {
                const target = e.target as HTMLElement
                const li = target.closest('[data-sd-domain]') as HTMLElement | null
                const domain = li?.dataset.sdDomain ?? null
                setHovered(domain)
                setHoveredDel(target.closest('.kb-sitedata-del') ? domain : null)
              }}
              onMouseLeave={() => {
                setHovered(null)
                setHoveredDel(null)
              }}
            >
              {filtered.map((entry) => (
                <li
                  key={entry.domain}
                  data-sd-domain={entry.domain}
                  className={cx('kb-sitedata-row', { 'is-hover': hovered === entry.domain })}
                >
                  <span className="kb-sitedata-domain">{entry.domain}</span>
                  <button
                    type="button"
                    className={cx('kb-sitedata-del', { 'is-hot': hoveredDel === entry.domain })}
                    aria-label={`Remove data for ${entry.domain}`}
                    title={`Remove data for ${entry.domain}`}
                    onClick={() => deleteOne.mutate(entry.domain)}
                  >
                    <XIcon />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>

        <ConfirmDialog
          open={confirming !== null}
          title={confirming ? `Clear all site data in ${confirming.container.name}?` : ''}
          message={
            'This removes cookies, cache and local storage for every site in this container ' +
            'and can’t be undone.'
          }
          confirmLabel="Clear all"
          danger
          onConfirm={() => {
            if (confirming) clearAll.mutate(confirming.container.id)
            setConfirming(null)
          }}
          onCancel={() => setConfirming(null)}
        />
      </SettingsGroup>
    </section>
  )
}
