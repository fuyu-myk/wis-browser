// Settings a restore held back (`features/settings/lib/backupHeld.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { heldPatch } from '../../src/features/settings/lib/backupHeld.ts'

const held = (settings) => ({ settings, workspaces: [], changes: ['x'] })

test('held settings apply as the backup had them', () => {
  const settings = { fraud_warning_enabled: false, userscripts: [] }
  assert.deepEqual(heldPatch(held(settings), []), settings)
  const current = [{ pattern: 'mail.example', workspace_id: 'ws-mine' }]
  assert.deepEqual(heldPatch(held({ link_routes: [] }), current).link_routes, current)
})

test('held link routes join the current ones, the backup winning a shared site', () => {
  const current = [
    { pattern: 'bank.example', workspace_id: 'ws-mine' },
    { pattern: 'mail.example', workspace_id: 'ws-mine' },
  ]
  const imported = [{ pattern: 'bank.example', workspace_id: 'ws-backup' }]
  assert.deepEqual(heldPatch(held({ link_routes: imported }), current).link_routes, [
    { pattern: 'mail.example', workspace_id: 'ws-mine' },
    { pattern: 'bank.example', workspace_id: 'ws-backup' },
  ])
})
