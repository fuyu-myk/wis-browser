/** Settings > About: the version, checking for updates, and installing one. */

import { useEffect, useState } from 'react'
import { getVersion } from '@tauri-apps/api/app'

import type { AppUpdateStatus } from '@/bindings/types'
import { SettingsGroup } from '@/components/SettingsGroup'
import { useUpdateStatus } from '@/features/updates/hooks/useUpdateStatus'

export function AboutSection() {
  const { status, restarting, restart, checkNow } = useUpdateStatus()
  const [version, setVersion] = useState<string | null>(null)

  useEffect(() => {
    void getVersion()
      .then(setVersion)
      .catch(() => undefined)
  }, [])

  return (
    <section id="about" className="sec">
      <h2 className="sec-h">About</h2>
      <SettingsGroup>
        <div className="row">
          <div className="l">
            <span>{version ? `Wis ${version}` : 'Wis'}</span>
            <span>{statusLine(status)}</span>
          </div>
          {status.state === 'ready' || status.state === 'installing' ? (
            <button
              type="button"
              className="kb-btn is-primary"
              onClick={restart}
              disabled={restarting || status.state === 'installing'}
            >
              Restart to update
            </button>
          ) : (
            <button
              type="button"
              className="kb-btn"
              onClick={checkNow}
              disabled={status.state === 'checking' || import.meta.env.DEV}
            >
              Check for updates
            </button>
          )}
        </div>
        {status.state === 'ready' && status.notes && <p className="kb-update-notes">{status.notes}</p>}
      </SettingsGroup>
    </section>
  )
}

function statusLine(status: AppUpdateStatus): string {
  if (status.state === 'ready') return `Wis ${status.version} is ready. Restart to install it.`
  if (status.state === 'installing') return `Installing Wis ${status.version}…`
  if (import.meta.env.DEV) return 'Development builds do not check for updates.'
  switch (status.state) {
    case 'checking':
      return 'Checking for updates…'
    case 'up_to_date':
      return 'Wis is up to date.'
    case 'failed':
      return status.message
    default:
      return 'Wis checks for updates when it opens and every few hours.'
  }
}
