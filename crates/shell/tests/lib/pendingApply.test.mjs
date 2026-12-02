// A debounced background edit (`features/workspaces/lib/pendingApply.ts`): it goes to the workspace
// it was made in, and closing the editor sends it rather than dropping it.

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { pendingApply } from '../../src/features/workspaces/lib/pendingApply.ts'

function recorder(t) {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const sent = []
  const pending = pendingApply((id, value) => sent.push([id, value]), 150)
  return { sent, pending }
}

test('a burst of edits is sent once, with the last value, after the pause', (t) => {
  const { sent, pending } = recorder(t)
  pending.schedule('a', 1)
  t.mock.timers.tick(100)
  pending.schedule('a', 2)
  t.mock.timers.tick(149)
  assert.deepEqual(sent, [])
  t.mock.timers.tick(1)
  assert.deepEqual(sent, [['a', 2]])
})

test('flushing sends the waiting edit now, and only once', (t) => {
  const { sent, pending } = recorder(t)
  pending.schedule('a', 1)
  pending.flush()
  assert.deepEqual(sent, [['a', 1]])
  t.mock.timers.tick(500)
  pending.flush()
  assert.deepEqual(sent, [['a', 1]])
})

test('cancelling drops the waiting edit', (t) => {
  const { sent, pending } = recorder(t)
  pending.schedule('a', 1)
  pending.cancel()
  t.mock.timers.tick(500)
  assert.deepEqual(sent, [])
})

test("an edit in another workspace sends the first workspace's edit to that workspace first", (t) => {
  const { sent, pending } = recorder(t)
  pending.schedule('a', 1)
  pending.schedule('b', 2)
  assert.deepEqual(sent, [['a', 1]])
  t.mock.timers.tick(150)
  assert.deepEqual(sent, [['a', 1], ['b', 2]])
})

test('it is used again after a flush or a cancel, and with nothing waiting neither sends', (t) => {
  const { sent, pending } = recorder(t)
  pending.flush()
  pending.cancel()
  pending.schedule('a', 1)
  pending.flush()
  pending.schedule('a', 2)
  pending.cancel()
  pending.schedule('a', 3)
  t.mock.timers.tick(150)
  assert.deepEqual(sent, [['a', 1], ['a', 3]])
})
