/**
 * "Restart to update", once a new Wis has downloaded: a pill above the
 * sidebar footer, or in the top row where the sidebar is not shown (top
 * tabs, focus mode). Later hides it until the next launch.
 */

import { useEffect } from 'react'

import { useUpdateStatus } from '@/features/updates/hooks/useUpdateStatus'
import { announce } from '@/lib/announce'
import { RefreshIcon, XIcon } from '@/lib/icons'

interface UpdateNoticeProps {
  placement: 'side' | 'top'
}

export function UpdateNotice({ placement }: UpdateNoticeProps) {
  const { status, restarting: clicked, restart, later } = useUpdateStatus()
  const ready = status.state === 'ready' && !status.dismissed ? status.version : null

  useEffect(() => {
    if (ready && document.hasFocus()) announce(`Wis ${ready} is ready. Restart to update.`)
  }, [ready])

  const version = ready ?? (status.state === 'installing' ? status.version : null)
  if (!version) return null
  const restarting = clicked || status.state === 'installing'

  return (
    <div className={`kb-update-pill is-${placement}${restarting ? ' is-restarting' : ''}`}>
      <button
        type="button"
        className="kb-update-pill-restart"
        title={`Install Wis ${version} and restart`}
        onClick={restart}
        disabled={restarting}
      >
        <RefreshIcon />
        <span>{restarting ? 'Restarting…' : 'Restart to update'}</span>
      </button>
      {!restarting && (
        <button type="button" className="kb-update-pill-later" aria-label="Later" title="Later" onClick={later}>
          <XIcon />
        </button>
      )}
    </div>
  )
}
