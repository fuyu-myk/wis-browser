import type { ImportSummary } from '@/bindings/types'

function counted(count: number, one: string, many = `${one}s`): string {
  return `${count} ${count === 1 ? one : many}`
}

/** The profile's part of a restore, or null when it added nothing. */
function profileParts(summary: ImportSummary): string | null {
  if (summary.workspaces_added === 0 && summary.containers_added === 0) return null
  const counts: Array<[number, string, string?]> = [
    [summary.workspaces_added, 'workspace'],
    [summary.containers_added, 'container'],
    [summary.bookmarks_added, 'bookmark'],
    [summary.history_added, 'history entry', 'history entries'],
    [summary.canvases_added, 'canvas', 'canvases'],
    [summary.images_added, 'image'],
  ]
  return counts
    .filter(([count]) => count > 0)
    .map(([count, one, many]) => counted(count, one, many))
    .join(' + ')
}

/** The line a restore ends with: what came in, what was left out, what waits. */
export function restoreMessage(summary: ImportSummary): string {
  const applied: string[] = []
  if (summary.settings) applied.push('settings & themes')
  const profile = profileParts(summary)
  if (profile) applied.push(profile)
  if (summary.scene_files_added > 0) applied.push(counted(summary.scene_files_added, 'scene file'))
  if (summary.passwords_added > 0) applied.push(counted(summary.passwords_added, 'saved password'))
  if (summary.addresses_added > 0) {
    applied.push(counted(summary.addresses_added, 'address', 'addresses'))
  }
  if (summary.cards_added > 0) applied.push(counted(summary.cards_added, 'card'))

  const lines = [
    applied.length
      ? `Restored ${applied.join(', ')}.`
      : 'Nothing new to restore (same-named workspaces are skipped).',
  ]
  if (summary.global_kept) {
    lines.push(
      'Workspaces from the backup’s Global container joined yours, keeping their own route and protection.',
    )
  }
  if (summary.vault_skipped) {
    lines.push(
      'Saved passwords, addresses and cards were left out: ' +
        'set up your vault under Vault, then restore again.',
    )
  }
  if (summary.images_incomplete) lines.push('Some canvas images could not be restored.')
  if (summary.scene_files_skipped > 0) {
    const left = summary.scene_files_skipped === 1 ? 'was' : 'were'
    lines.push(
      `${counted(summary.scene_files_skipped, 'scene file')} ${left} left out: ` +
        'Wis keeps up to 32, and reads only scene files it knows.',
    )
  }
  if (summary.held) lines.push('Choose below whether to restore the rest.')
  return lines.join(' ')
}
