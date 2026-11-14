// Settings a restore held back (`features/settings/lib/backupHeld.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { heldPatch, restoreContainers } from '../../src/features/settings/lib/backupHeld.ts'

const held = (settings) => ({ settings, containers: [], changes: ['x'] })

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

function setters(failing = new Set()) {
  const calls = []
  const record = (name) => async (id, value) => {
    if (failing.has(id)) throw new Error(`${id} is gone`)
    calls.push([name, id, value])
  }
  return {
    calls,
    setContainerUpstream: record('upstream'),
    setContainerPrivacyMode: record('mode'),
    setContainerLockdown: record('lockdown'),
  }
}

const container = (id, change) => ({ id, name: id, privacy_mode: null, lockdown: null, ...change })

test('held containers take what waited, a null route connecting directly', async () => {
  const set = setters()
  const tor = { kind: 'tor' }
  const result = await restoreContainers(
    {
      settings: {},
      changes: ['x'],
      containers: [
        container('ctr_global', { upstream: null, lockdown: false }),
        container('ctr_work', { upstream: tor, privacy_mode: 'strict', lockdown: true }),
        container('ctr_open', { privacy_mode: 'permissive' }),
        container('ctr_same', {}),
      ],
    },
    set,
  )
  assert.deepEqual(result, { missed: 0, failure: null })
  assert.deepEqual(set.calls, [
    ['upstream', 'ctr_global', null],
    ['lockdown', 'ctr_global', false],
    ['upstream', 'ctr_work', tor],
    ['mode', 'ctr_work', 'strict'],
    ['lockdown', 'ctr_work', true],
    ['mode', 'ctr_open', 'permissive'],
  ])
})

test('a container that cannot take its changes is counted and the rest go on', async () => {
  const set = setters(new Set(['ctr_gone']))
  const result = await restoreContainers(
    {
      settings: {},
      changes: ['x'],
      containers: [
        container('ctr_gone', { privacy_mode: 'strict' }),
        container('ctr_here', { privacy_mode: 'strict' }),
      ],
    },
    set,
  )
  assert.equal(result.missed, 1)
  assert.match(String(result.failure), /ctr_gone is gone/)
  assert.deepEqual(set.calls, [['mode', 'ctr_here', 'strict']])
})
