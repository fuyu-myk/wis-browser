// Events between one window's chrome and its overlays (`lib/windowEvents.ts`).

import assert from 'node:assert/strict'
import { beforeEach, test } from 'node:test'

import { emitInWindow, listenInWindow } from '../../src/lib/windowEvents.ts'
import { installTauri } from '../support/l3-harness.mjs'

let ipc
beforeEach(() => {
  ipc = installTauri({ label: 'win-2' })
})

test('an event names the window it was emitted in', async () => {
  await emitInWindow('wis-test-open', { x: 4 })
  await emitInWindow('wis-test-done')
  assert.deepEqual(ipc.argsOf('plugin:event|emit'), [
    { event: 'wis-test-open', payload: { x: 4, window: 'win-2' } },
    { event: 'wis-test-done', payload: { window: 'win-2' } },
  ])
})

test("a listener hears its own window's events and no other's", async () => {
  const heard = []
  await listenInWindow('wis-test-open', (payload) => heard.push(payload))
  ipc.deliver('wis-test-open', { x: 1, window: 'main' })
  ipc.deliver('wis-test-open', { x: 2 })
  ipc.deliver('wis-test-open', null)
  ipc.deliver('wis-test-open', { x: 3, window: 'win-2' })
  assert.deepEqual(heard, [{ x: 3, window: 'win-2' }])
})

test('a payload naming its own window cannot be relabelled by its fields', async () => {
  await emitInWindow('wis-test-open', { window: 'main' })
  assert.deepEqual(ipc.argsOf('plugin:event|emit')[0].payload, { window: 'win-2' })
})
