// The in-order runner overlays use so a hide never lands before an earlier show
// (`lib/serialQueue.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { serialQueue } from '../../src/lib/serialQueue.ts'

const later = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

test('a call starts only after the one before it settles', async () => {
  const run = serialQueue()
  const log = []
  const slow = run(async () => {
    log.push('show start')
    await later(20)
    log.push('show end')
  })
  const fast = run(async () => {
    log.push('hide')
  })
  await Promise.all([slow, fast])
  assert.deepEqual(log, ['show start', 'show end', 'hide'])
})

test('each call resolves to its own result', async () => {
  const run = serialQueue()
  const [a, b] = await Promise.all([run(async () => 1), run(async () => 2)])
  assert.equal(a, 1)
  assert.equal(b, 2)
})

test('a failed call rejects for its caller and the next still runs', async () => {
  const run = serialQueue()
  const failed = run(async () => {
    throw new Error('gone')
  })
  const next = run(async () => 'ran')
  await assert.rejects(failed, /gone/)
  assert.equal(await next, 'ran')
})
