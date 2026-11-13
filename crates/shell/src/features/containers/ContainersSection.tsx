import { useEffect, useRef, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'

import { commands } from '@/bindings/commands'
import type {
  BrowserState,
  Container,
  ContainerId,
  UserSettings,
  UserSettingsPatch,
} from '@/bindings/types'
import { Segmented } from '@/components/controls'
import { ConfirmDialog } from '@/components/ConfirmDialog'
import { SettingsGroup } from '@/components/SettingsGroup'
import { ContainerSettings } from '@/features/containers/ContainerSettings'
import { VaultRow } from '@/features/vault/components/VaultRow'
import { errorMessage } from '@/lib/errors'
import { scrollBehavior } from '@/lib/motion'
import {
  containerEntries,
  containerMarks,
  OPEN_CONTAINER_EVENT,
  PRIVACY_DESCRIPTIONS,
  PRIVACY_OPTIONS,
  removalMessage,
  usersLine,
  type ContainerEntry,
} from '@/features/workspaces/lib/containers'
import { BROWSER_STATE_KEY } from '@/hooks/useBrowserState'

interface ContainersSectionProps {
  state: BrowserState | undefined
  settings: UserSettings
  onUpdate: (patch: UserSettingsPatch) => void
}

export function ContainersSection({ state, settings, onUpdate }: ContainersSectionProps) {
  const qc = useQueryClient()
  const [openId, setOpenId] = useState<ContainerId | null>(null)
  const [made, setMade] = useState<ContainerId | null>(null)
  const [removing, setRemoving] = useState<ContainerEntry | null>(null)
  const newButton = useRef<HTMLButtonElement | null>(null)

  useEffect(() => {
    const onOpen = (e: Event) => {
      const id = (e as CustomEvent<ContainerId>).detail
      setOpenId(id)
      requestAnimationFrame(() => {
        const row = document.getElementById(rowId(id))
        row?.scrollIntoView({ behavior: scrollBehavior(), block: 'nearest' })
        row?.querySelector<HTMLElement>('.kb-vault-head')?.focus({ preventScroll: true })
      })
    }
    window.addEventListener(OPEN_CONTAINER_EVENT, onOpen)
    return () => window.removeEventListener(OPEN_CONTAINER_EVENT, onOpen)
  }, [])

  const entries = containerEntries(state)

  const remove = useMutation({
    mutationFn: (id: ContainerId) => commands.deleteContainer(id),
    onSuccess: () => {
      setOpenId(null)
      requestAnimationFrame(() => newButton.current?.focus())
    },
    onSettled: () => qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }),
  })

  const create = useMutation({
    mutationFn: () => commands.createContainer(),
    onSuccess: async (container) => {
      await qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY })
      setMade(container.id)
      setOpenId(container.id)
    },
  })

  return (
    <section id="containers" className="sec">
      <h2 className="sec-h">Containers</h2>
      <SettingsGroup caption="New containers">
        <div className="row">
          <div className="l">
            <span>Protection</span>
            <span>{PRIVACY_DESCRIPTIONS[settings.default_privacy_mode]}</span>
          </div>
          <Segmented
            value={settings.default_privacy_mode}
            onChange={(default_privacy_mode) => onUpdate({ default_privacy_mode })}
            options={PRIVACY_OPTIONS}
            ariaLabel="Protection of new containers"
          />
        </div>
      </SettingsGroup>
      <SettingsGroup caption="Containers">
        <div className="row">
          <div className="l">
            <span>Another container</span>
            {create.isError ? (
              <span className="is-error" role="alert">
                {errorMessage(create.error)}
              </span>
            ) : (
              <span>Keeps its own logins and site data, route and protection.</span>
            )}
          </div>
          <button
            ref={newButton}
            type="button"
            className="kb-btn"
            onClick={() => create.mutate()}
            disabled={create.isPending}
          >
            New container
          </button>
        </div>
        <div className="kb-vault-panel">
          <ul className="kb-vault-list">
            {entries.map(({ container, users }) => (
              <VaultRow
                key={container.id}
                rowId={rowId(container.id)}
                title={container.name}
                detail={usersLine(users)}
                badge={<ContainerBadges container={container} />}
                open={openId === container.id}
                onToggle={() => {
                  remove.reset()
                  setMade(null)
                  setOpenId(openId === container.id ? null : container.id)
                }}
              >
                <ContainerSettings
                  container={container}
                  users={users}
                  otherNames={entries
                    .filter((e) => e.container.id !== container.id)
                    .map((e) => e.container.name)}
                  focusName={made === container.id}
                  onNameFocused={() => setMade(null)}
                  removing={remove.isPending}
                  onRemove={() => setRemoving({ container, users })}
                />
              </VaultRow>
            ))}
          </ul>
        </div>
        {remove.isError && (
          <p className="kb-ctr-error" role="alert">
            {errorMessage(remove.error)}
          </p>
        )}
      </SettingsGroup>
      <ConfirmDialog
        open={removing !== null}
        title={removing ? `Remove ${removing.container.name}?` : ''}
        message={removing ? removalMessage(removing.users) : undefined}
        confirmLabel="Remove"
        danger
        onConfirm={() => {
          if (removing) {
            remove.reset()
            remove.mutate(removing.container.id)
          }
          setRemoving(null)
        }}
        onCancel={() => setRemoving(null)}
      />
    </section>
  )
}

const rowId = (id: ContainerId): string => `container-${id}`

function ContainerBadges({ container }: { container: Container }) {
  const marks = containerMarks(container)
  if (marks.length === 0) return null
  return (
    <span className="kb-ctr-badges">
      {marks.map((mark) => (
        <span key={mark} className="kb-ctr-badge">
          {mark}
        </span>
      ))}
    </span>
  )
}
