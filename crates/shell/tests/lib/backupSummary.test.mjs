// The line a restore ends with (`features/settings/lib/backupSummary.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { restoreMessage } from '../../src/features/settings/lib/backupSummary.ts'

const NOTHING = {
  settings: null,
  held: null,
  workspaces_added: 0,
  containers_added: 0,
  bookmarks_added: 0,
  history_added: 0,
  canvases_added: 0,
  images_added: 0,
  images_incomplete: false,
  passwords_added: 0,
  addresses_added: 0,
  cards_added: 0,
  vault_skipped: false,
  global_kept: false,
}

const summary = (fields) => ({ ...NOTHING, ...fields })

test('one of each reads singular', () => {
  const one = summary({
    workspaces_added: 1,
    containers_added: 1,
    bookmarks_added: 1,
    history_added: 1,
    canvases_added: 1,
    images_added: 1,
    passwords_added: 1,
    addresses_added: 1,
    cards_added: 1,
  })
  assert.equal(
    restoreMessage(one),
    'Restored 1 workspace + 1 container + 1 bookmark + 1 history entry + 1 canvas + 1 image, ' +
      '1 saved password, 1 address, 1 card.',
  )
})

test('more than one reads plural', () => {
  const two = summary({
    settings: {},
    workspaces_added: 2,
    bookmarks_added: 2,
    history_added: 2,
    canvases_added: 2,
    images_added: 2,
    passwords_added: 2,
    addresses_added: 2,
    cards_added: 2,
  })
  assert.equal(
    restoreMessage(two),
    'Restored settings & themes, 2 workspaces + 2 bookmarks + 2 history entries + 2 canvases + ' +
      '2 images, 2 saved passwords, 2 addresses, 2 cards.',
  )
})

test('nothing new says why', () => {
  assert.equal(
    restoreMessage(NOTHING),
    'Nothing new to restore (same-named workspaces are skipped).',
  )
})

test('a Global that kept its own says so before the held question', () => {
  const kept = summary({
    workspaces_added: 1,
    global_kept: true,
    images_incomplete: true,
    vault_skipped: true,
    held: { settings: {}, containers: [], changes: ['x'] },
  })
  assert.equal(
    restoreMessage(kept),
    'Restored 1 workspace. Workspaces from the backup’s Global container joined yours, keeping ' +
      'their own route and protection. Saved passwords, addresses and cards were left out: set up ' +
      'your vault under Vault, then restore again. Some canvas images could not be restored. ' +
      'Choose below whether to restore the rest.',
  )
})
