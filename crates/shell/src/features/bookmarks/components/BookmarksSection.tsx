import { useState } from 'react'

import { commands } from '@/bindings/commands'
import type { WorkspaceId } from '@/bindings/types'
import { cx } from '@/lib/cx'
import { errorMessage } from '@/lib/errors'
import { bookmarkImportSummary } from '@/features/data-import/importSummary'
import { useAnnounce } from '@/hooks/useAnnounce'
import { SettingsGroup } from '@/components/SettingsGroup'

interface Status {
  kind: 'ok' | 'err'
  text: string
}

interface BookmarksSectionProps {
  workspaceId: WorkspaceId | null
  privateWorkspace: boolean
}

export function BookmarksSection({ workspaceId, privateWorkspace }: BookmarksSectionProps) {
  const [busy, setBusy] = useState(false)
  const [status, setStatus] = useState<Status | null>(null)
  useAnnounce(status?.kind === 'ok' && status.text)

  const importHtml = async () => {
    if (!workspaceId) return
    setStatus(null)
    setBusy(true)
    try {
      const stats = await commands.importBookmarksHtml(workspaceId)
      if (!stats) return
      setStatus({
        kind: 'ok',
        text: bookmarkImportSummary(stats, 'No bookmarks found in that file.'),
      })
    } catch (error: unknown) {
      setStatus({ kind: 'err', text: errorMessage(error) })
    } finally {
      setBusy(false)
    }
  }

  const exportHtml = async () => {
    if (!workspaceId) return
    setStatus(null)
    setBusy(true)
    try {
      const written = await commands.exportBookmarksHtml(workspaceId)
      if (written) setStatus({ kind: 'ok', text: 'Bookmarks exported.' })
    } catch (error: unknown) {
      setStatus({ kind: 'err', text: errorMessage(error) })
    } finally {
      setBusy(false)
    }
  }

  return (
    <section id="bookmarks" className="sec">
      <h2 className="sec-h">Bookmarks</h2>
      <SettingsGroup>
        <div className="row">
          <div className="l">
            <span>Import from HTML</span>
            <span>
              {privateWorkspace
                ? 'Bookmarks are disabled in private workspaces.'
                : 'Bring bookmarks from another browser: export them there as an HTML ' +
                  'file, then pick it here. Nested folders are combined into one level; ' +
                  'duplicates are skipped.'}
            </span>
          </div>
          <button
            type="button"
            className="kb-btn"
            onClick={() => void importHtml()}
            disabled={busy || privateWorkspace || !workspaceId}
          >
            Import…
          </button>
        </div>
        <div className="row">
          <div className="l">
            <span>Export to HTML</span>
            <span>Save this workspace&apos;s bookmarks as a file any browser can import.</span>
          </div>
          <button
            type="button"
            className="kb-btn"
            onClick={() => void exportHtml()}
            disabled={busy || !workspaceId}
          >
            Export…
          </button>
        </div>
        {status && (
          <p
            className={cx('kb-backup-status', { 'is-error': status.kind === 'err' })}
            role={status.kind === 'err' ? 'alert' : undefined}
          >
            {status.text}
          </p>
        )}
      </SettingsGroup>
    </section>
  )
}
