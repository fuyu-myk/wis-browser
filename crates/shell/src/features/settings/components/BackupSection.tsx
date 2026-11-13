/**
 * Settings -> Backup & restore. Exports selected categories to a passphrase-
 * encrypted `.wisbackup` file (Argon2id + ChaCha20-Poly1305, done natively) and
 * restores one by merging it in. The backend returns the decrypted, re-minted
 * payload; this component applies it through the existing settings commands so
 * the merge reuses their validation and side effects.
 */

import { useEffect, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'

import { commands } from '@/bindings/commands'
import type {
  BrowserState,
  CustomTheme,
  Held,
  ImportSummary,
  UserSettings,
  UserSettingsPatch,
} from '@/bindings/types'
import { Switch } from '@/components/controls'
import { useVaultConfirm } from '@/features/vault/components/VaultPassword'
import { cx } from '@/lib/cx'
import { errorMessage } from '@/lib/errors'
import { withImportedRoutes } from '@/features/site/lib/linkRoutes'
import { MIN_PASSPHRASE_CHARS, passphraseTooShort } from '@/features/settings/lib/backupPassphrase'
import { heldPatch } from '@/features/settings/lib/backupHeld'
import { BackupHeld } from '@/features/settings/components/BackupHeld'
import { BROWSER_STATE_KEY } from '@/hooks/useBrowserState'
import { useAnnounce } from '@/hooks/useAnnounce'
import { SettingsGroup } from '@/components/SettingsGroup'
import { containerOf } from '@/features/workspaces/lib/containers'

interface BackupSectionProps {
  settings: UserSettings
}

interface Status {
  kind: 'ok' | 'err'
  text: string
}

/** Two themes are "the same" when their name and token values match, so a
 *  re-import of a backup doesn't pile up duplicate copies. */
function sameTheme(a: CustomTheme, b: CustomTheme): boolean {
  return a.name === b.name && JSON.stringify(a.tokens) === JSON.stringify(b.tokens)
}

/** Applies each held workspace proxy and protection to the workspace's
 *  container, counting the ones that fail. */
async function restoreWorkspaces(held: Held): Promise<{ missed: number; failure: unknown }> {
  let missed = 0
  let failure: unknown = null
  let restored: BrowserState
  try {
    restored = await commands.getBrowserState()
  } catch (error: unknown) {
    return { missed: held.workspaces.length, failure: error }
  }
  for (const workspace of held.workspaces) {
    try {
      const container = containerOf(restored, workspace.id)
      if (!container) throw new Error('This workspace is no longer here.')
      if (workspace.upstream) await commands.setContainerUpstream(container.id, workspace.upstream)
      if (workspace.privacy_mode) {
        await commands.setContainerPrivacyMode(container.id, workspace.privacy_mode)
      }
    } catch (error: unknown) {
      missed += 1
      failure ??= error
    }
  }
  return { missed, failure }
}

export function BackupSection({ settings }: BackupSectionProps) {
  const qc = useQueryClient()
  const { confirm, prompt } = useVaultConfirm()
  const [includeSettings, setIncludeSettings] = useState(true)
  const [includeProfile, setIncludeProfile] = useState(false)
  const [includeHistory, setIncludeHistory] = useState(false)
  const [includeCanvases, setIncludeCanvases] = useState(true)
  const [includeVault, setIncludeVault] = useState(false)
  const [exportPass, setExportPass] = useState('')
  const [importPass, setImportPass] = useState('')
  const [busy, setBusy] = useState(false)
  const [status, setStatus] = useState<Status | null>(null)
  const [held, setHeld] = useState<Held | null>(null)
  const restoreButton = useRef<HTMLButtonElement>(null)
  const chose = useRef(false)
  useEffect(() => {
    if (held || busy || !chose.current) return
    chose.current = false
    restoreButton.current?.focus()
  }, [held, busy])
  useAnnounce(status?.kind === 'ok' && status.text)

  const runExport = async () => {
    setStatus(null)
    if (passphraseTooShort(exportPass)) {
      setStatus({
        kind: 'err',
        text: `Use a passphrase of at least ${MIN_PASSPHRASE_CHARS} characters.`,
      })
      return
    }
    if (!includeSettings && !includeProfile && !includeVault) {
      setStatus({ kind: 'err', text: 'Select at least one category to back up.' })
      return
    }
    const consent = includeVault ? await confirm() : { password: null }
    if (!consent) return
    setBusy(true)
    try {
      const options = {
        settings: includeSettings,
        profile: includeProfile,
        history: includeProfile && includeHistory,
        canvases: includeProfile && includeCanvases,
        vault: includeVault,
      }
      const saved = await commands.exportBackup(exportPass, options, consent.password)
      if (saved) {
        setExportPass('')
        setStatus({
          kind: 'ok',
          text: 'Backup saved. Keep the passphrase safe as it cannot be recovered.',
        })
      }
    } catch (error: unknown) {
      setStatus({ kind: 'err', text: errorMessage(error) })
    } finally {
      setBusy(false)
    }
  }

  const runImport = async () => {
    setStatus(null)
    setHeld(null)
    chose.current = false
    if (!importPass.trim()) {
      setStatus({ kind: 'err', text: "Enter the backup's passphrase." })
      return
    }
    const consent = await confirm()
    if (!consent) return
    setBusy(true)
    try {
      const summary: ImportSummary | null = await commands.importBackup(importPass, consent.password)
      if (!summary) return // cancelled
      const applied: string[] = []
      if (summary.settings) {
        const imported = summary.settings
        // Merge themes: append only those not already present by name + content
        // (the backend re-minted ids), so a self-import never duplicates. Then
        // apply the rest of the settings.
        const newThemes = imported.custom_themes.filter(
          (it) => !settings.custom_themes.some((cur) => sameTheme(cur, it)),
        )
        const mergedThemes = [...settings.custom_themes, ...newThemes]
        let active = imported.active_theme ?? null
        if (active && !mergedThemes.some((t) => t.id === active)) {
          const dup = imported.custom_themes.find((t) => t.id === active)
          active = (dup && settings.custom_themes.find((cur) => sameTheme(cur, dup))?.id) ?? null
        }
        const patch = {
          ...imported,
          custom_themes: mergedThemes,
          link_routes: withImportedRoutes(settings.link_routes, imported.link_routes),
        } as UserSettingsPatch
        await commands.updateSettings(patch)
        if (active) await commands.setActiveTheme(active)
        applied.push('settings & themes')
      }
      if (summary.workspaces_added > 0) {
        const bits = [`${summary.workspaces_added} workspace${summary.workspaces_added === 1 ? '' : 's'}`]
        if (summary.bookmarks_added > 0) bits.push(`${summary.bookmarks_added} bookmarks`)
        if (summary.history_added > 0) bits.push(`${summary.history_added} history entries`)
        if (summary.canvases_added > 0) {
          bits.push(`${summary.canvases_added} canvas${summary.canvases_added === 1 ? '' : 'es'}`)
        }
        if (summary.images_added > 0) {
          bits.push(`${summary.images_added} image${summary.images_added === 1 ? '' : 's'}`)
        }
        applied.push(bits.join(' + '))
      }
      if (summary.passwords_added > 0) {
        applied.push(`${summary.passwords_added} saved password${summary.passwords_added === 1 ? '' : 's'}`)
        await qc.invalidateQueries({ queryKey: ['vault-list'] })
        await qc.invalidateQueries({ queryKey: ['vault-status'] })
      }
      if (summary.addresses_added > 0) {
        applied.push(`${summary.addresses_added} address${summary.addresses_added === 1 ? '' : 'es'}`)
        await qc.invalidateQueries({ queryKey: ['address-list'] })
      }
      if (summary.cards_added > 0) {
        applied.push(`${summary.cards_added} card${summary.cards_added === 1 ? '' : 's'}`)
        await qc.invalidateQueries({ queryKey: ['card-list'] })
      }
      await qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY })
      setImportPass('')
      const skipped = summary.vault_skipped
        ? ' Saved passwords, addresses and cards were left out: set up your vault under Vault, then restore again.'
        : ''
      const cut = summary.images_incomplete
        ? ' Some canvas images could not be restored.'
        : ''
      const asking = summary.held ? ' Choose below whether to restore the rest.' : ''
      setHeld(summary.held ?? null)
      setStatus({
        kind: 'ok',
        text:
          (applied.length
            ? `Restored ${applied.join(', ')}.`
            : 'Nothing new to restore (same-named workspaces are skipped).') +
          skipped +
          cut +
          asking,
      })
    } catch (error: unknown) {
      setStatus({ kind: 'err', text: errorMessage(error) })
    } finally {
      setBusy(false)
    }
  }

  const chooseHeld = async (restore: boolean) => {
    if (!held) return
    chose.current = true
    if (!restore) {
      setHeld(null)
      setStatus({ kind: 'ok', text: 'Kept your current settings.' })
      return
    }
    setBusy(true)
    try {
      const { link_routes: routes } = await commands.getSettings()
      await commands.updateSettings(heldPatch(held, routes))
      const { missed, failure } = await restoreWorkspaces(held)
      await qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY })
      setHeld(null)
      const kept = missed === 1 ? '1 workspace kept its' : `${missed} workspaces kept their`
      setStatus(
        missed
          ? {
              kind: 'err',
              text: `Restored the listed settings, but ${kept} current proxy and protection: ${errorMessage(failure)}`,
            }
          : { kind: 'ok', text: 'Restored the listed settings too.' },
      )
    } catch (error: unknown) {
      chose.current = false
      setStatus({ kind: 'err', text: errorMessage(error) })
    } finally {
      setBusy(false)
    }
  }

  return (
    <section id="backup" className="sec">
      <h2 className="sec-h">Backup &amp; restore</h2>

      <SettingsGroup caption="Include">
        <div className="row">
          <div className="l">
            <span>Settings, shortcuts &amp; themes</span>
            <span>Layout, keyboard shortcuts, new-tab setup, and custom themes.</span>
          </div>
          <Switch
            checked={includeSettings}
            onChange={setIncludeSettings}
            label="Include settings and themes"
          />
        </div>

        <div className="row">
          <div className="l">
            <span>Workspaces, tabs &amp; bookmarks</span>
            <span>Your workspaces with their tabs, split layout, folders, and bookmarks. Imported as new workspaces; same-named ones are skipped.</span>
          </div>
          <Switch
            checked={includeProfile}
            onChange={setIncludeProfile}
            label="Include workspaces, tabs and bookmarks"
          />
        </div>

        <div className="row">
          <div className="l">
            <span>Browsing history</span>
            <span>Visited URLs for the workspaces above (travels only with them).</span>
          </div>
          <Switch
            checked={includeHistory}
            onChange={setIncludeHistory}
            label="Include browsing history"
          />
        </div>

        <div className="row">
          <div className="l">
            <span>Canvases</span>
            <span>The canvases of the workspaces above, with their elements and images.</span>
          </div>
          <Switch
            checked={includeCanvases}
            onChange={setIncludeCanvases}
            label="Include canvases"
          />
        </div>

        <div className="row">
          <div className="l">
            <span>Saved passwords, addresses and cards</span>
            <span>Everything in your vault, re-encrypted under your backup passphrase. Unlocking your vault is required to include or restore them.</span>
          </div>
          <Switch
            checked={includeVault}
            onChange={setIncludeVault}
            label="Include saved passwords, addresses and cards"
          />
        </div>
      </SettingsGroup>

      <SettingsGroup caption="Export">
        <div className="row">
          <div className="l">
            <span>Backup passphrase</span>
            <span>
              At least {MIN_PASSPHRASE_CHARS} characters. Encrypts the file (Argon2id + ChaCha20-Poly1305). It
              cannot be recovered.
            </span>
          </div>
          <input
            type="password"
            className="kb-text-input"
            placeholder="passphrase"
            aria-label="Backup passphrase"
            value={exportPass}
            autoComplete="new-password"
            onChange={(e) => setExportPass(e.currentTarget.value)}
          />
        </div>
        <div className="row">
          <div className="l">
            <span>Export backup</span>
            <span>Save an encrypted .wisbackup file to move your profile elsewhere.</span>
          </div>
          <button type="button" className="kb-btn" onClick={() => void runExport()} disabled={busy}>
            Export backup…
          </button>
        </div>
      </SettingsGroup>

      <SettingsGroup caption="Restore">
        <div className="row">
          <div className="l">
            <span>Restore passphrase</span>
            <span>The passphrase the backup file was created with.</span>
          </div>
          <input
            type="password"
            className="kb-text-input"
            placeholder="passphrase"
            aria-label="Restore passphrase"
            value={importPass}
            autoComplete="off"
            onChange={(e) => setImportPass(e.currentTarget.value)}
          />
        </div>
        <div className="row">
          <div className="l">
            <span>Restore backup</span>
            <span>Open a .wisbackup file and merge it in. Imported items get fresh ids, your existing data is kept.</span>
          </div>
          <button
            ref={restoreButton}
            type="button"
            className="kb-btn"
            onClick={() => void runImport()}
            disabled={busy}
          >
            Restore backup…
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
        {held && (
          <BackupHeld held={held} busy={busy} onChoose={(restore) => void chooseHeld(restore)} />
        )}
        {prompt}
      </SettingsGroup>
    </section>
  )
}
