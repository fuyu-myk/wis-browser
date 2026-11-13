import { useEffect, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'

import { commands } from '@/bindings/commands'
import type { Container, PrivacyMode, Workspace } from '@/bindings/types'
import { Segmented, Switch } from '@/components/controls'
import { errorMessage } from '@/lib/errors'
import { isFeatureUnavailableHere } from '@/lib/platformSupport'
import { ContainerRoute } from '@/features/containers/ContainerRoute'
import { VaultActions } from '@/features/vault/components/VaultRow'
import { PRIVACY_DESCRIPTIONS, PRIVACY_OPTIONS } from '@/features/workspaces/lib/containers'
import { BROWSER_STATE_KEY } from '@/hooks/useBrowserState'

/** The longest a container's name may be (`MAX_CONTAINER_NAME_CHARS`). */
const MAX_NAME_CHARS = 120

interface ContainerSettingsProps {
  container: Container
  users: Workspace[]
  /** The other containers' names, which this one cannot take. */
  otherNames: string[]
  /** Focus the name field, for a container just made. */
  focusName: boolean
  onNameFocused: () => void
  /** Asks to remove the container; only saved ones offer it. */
  onRemove: () => void
  removing: boolean
}

export function ContainerSettings({
  container,
  users,
  otherNames,
  focusName,
  onNameFocused,
  onRemove,
  removing,
}: ContainerSettingsProps) {
  const qc = useQueryClient()
  const [error, setError] = useState<string | null>(null)
  const refresh = () => qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY })
  const run = (work: Promise<unknown>) => {
    setError(null)
    void work.catch((e: unknown) => setError(errorMessage(e))).finally(refresh)
  }

  return (
    <>
      {container.kind === 'regular' && (
        <NameRow
          container={container}
          otherNames={otherNames}
          focus={focusName}
          onFocused={onNameFocused}
          onError={setError}
          onSaved={refresh}
        />
      )}
      {users.length === 0 && (
        <div className="row kb-ctr-row">
          <div className="l">
            <span>Workspaces</span>
            <span>None yet. Pick this container in a workspace’s Container menu.</span>
          </div>
        </div>
      )}
      <div className="row kb-ctr-row">
        <div className="l">
          <span>Protection</span>
          <span>{PRIVACY_DESCRIPTIONS[container.privacy_mode]}</span>
        </div>
        <Segmented
          value={container.privacy_mode}
          onChange={(mode: PrivacyMode) =>
            run(commands.setContainerPrivacyMode(container.id, mode))
          }
          options={PRIVACY_OPTIONS}
          ariaLabel={`Protection of ${container.name}`}
        />
      </div>
      <ContainerRoute container={container} />
      {!isFeatureUnavailableHere('lockdown_mode') && (
        <div className="row kb-ctr-row">
          <div className="l">
            <span>Lockdown Mode</span>
            <span>
              Turns off what attacks most often exploit: the JavaScript compiler, WebAssembly,
              WebGL, WebRTC, service workers, and camera and microphone access. Some sites break.
              Open tabs reload.
            </span>
          </div>
          <Switch
            checked={container.lockdown}
            onChange={(on) => run(commands.setContainerLockdown(container.id, on))}
            label={`Lockdown Mode for ${container.name}`}
          />
        </div>
      )}
      {error !== null && (
        <p className="kb-ctr-error" role="alert">
          {error}
        </p>
      )}
      {container.kind === 'regular' && (
        <VaultActions
          removeLabel={`Remove ${container.name}`}
          removing={removing}
          onRemove={onRemove}
        />
      )}
    </>
  )
}

interface NameRowProps {
  container: Container
  otherNames: string[]
  focus: boolean
  onFocused: () => void
  onError: (message: string | null) => void
  onSaved: () => void
}

function NameRow({ container, otherNames, focus, onFocused, onError, onSaved }: NameRowProps) {
  const [draft, setDraft] = useState(container.name)
  const [seen, setSeen] = useState(container.name)
  const discard = useRef(false)
  const field = useRef<HTMLInputElement | null>(null)

  useEffect(() => {
    if (!focus) return
    field.current?.focus()
    field.current?.select()
    onFocused()
  }, [focus, onFocused])
  if (seen !== container.name) {
    setSeen(container.name)
    setDraft(container.name)
  }

  const save = () => {
    if (discard.current) {
      discard.current = false
      return
    }
    const name = draft.trim()
    if (name === container.name) return
    if (name === '') {
      setDraft(container.name)
      return
    }
    if (otherNames.includes(name)) {
      onError('Another container has the same name.')
      setDraft(container.name)
      return
    }
    onError(null)
    void commands
      .renameContainer(container.id, name)
      .catch((e: unknown) => {
        onError(errorMessage(e))
        setDraft(container.name)
      })
      .finally(onSaved)
  }

  return (
    <div className="row kb-ctr-row">
      <div className="l">
        <span>Name</span>
        <span>Shown in each workspace’s Container menu.</span>
      </div>
      <input
        type="text"
        className="kb-text-input"
        value={draft}
        maxLength={MAX_NAME_CHARS}
        ref={field}
        onChange={(e) => setDraft(e.currentTarget.value)}
        onBlur={save}
        onKeyDown={(e) => {
          if (e.key === 'Enter') e.currentTarget.blur()
          if (e.key === 'Escape') {
            discard.current = true
            setDraft(container.name)
            e.currentTarget.blur()
          }
        }}
        aria-label="Container name"
        spellCheck={false}
      />
    </div>
  )
}
