/**
 * The settings a restore held back, listed for the user to restore or skip.
 * Focus lands on the list, so Enter never picks for them, and returns there
 * when restoring them fails.
 */

import { useEffect, useRef } from 'react'

import type { Held } from '@/bindings/types'

interface BackupHeldProps {
  held: Held
  busy: boolean
  onChoose: (restore: boolean) => void
}

export function BackupHeld({ held, busy, onChoose }: BackupHeldProps) {
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!busy) box.current?.focus()
  }, [held, busy])

  return (
    <div
      ref={box}
      className="kb-backup-held"
      role="group"
      aria-labelledby="kb-backup-held-title"
      tabIndex={-1}
    >
      <p id="kb-backup-held-title">
        This backup also changes settings that affect your privacy and security. Restoring them
        puts the backup’s versions in place of yours:
      </p>
      <ul>
        {held.changes.map((line, index) => (
          <li key={`${index}:${line}`}>{line}</li>
        ))}
      </ul>
      <div className="kb-backup-held-actions">
        <button type="button" className="kb-btn" disabled={busy} onClick={() => onChoose(false)}>
          Skip these
        </button>
        <button type="button" className="kb-btn" disabled={busy} onClick={() => onChoose(true)}>
          Restore these too
        </button>
      </div>
    </div>
  )
}
