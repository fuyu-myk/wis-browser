// One chrome menu open at a time (`lib/menuGate.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { claimMenu, menuClaim } from '../../src/lib/menuGate.ts'

test('a menu that opens closes the one already open', () => {
  const gate = new EventTarget()
  const closed = []
  claimMenu(() => closed.push('a'), gate)
  claimMenu(() => closed.push('b'), gate)
  assert.deepEqual(closed, ['a'])
})

test('a menu never closes itself as it opens', () => {
  const gate = new EventTarget()
  let closed = 0
  claimMenu(() => closed++, gate)
  assert.equal(closed, 0)
})

test('a released menu is left alone', () => {
  const gate = new EventTarget()
  let closed = 0
  const release = claimMenu(() => closed++, gate)
  release()
  claimMenu(() => undefined, gate)
  assert.equal(closed, 0)
})

test('a closed menu hears no later opens', () => {
  const gate = new EventTarget()
  let closed = 0
  claimMenu(() => closed++, gate)
  claimMenu(() => undefined, gate)
  claimMenu(() => undefined, gate)
  assert.equal(closed, 1)
})

test('each open closes only the menu before it', () => {
  const gate = new EventTarget()
  const closed = []
  claimMenu(() => closed.push('a'), gate)
  claimMenu(() => closed.push('b'), gate)
  claimMenu(() => closed.push('c'), gate)
  assert.deepEqual(closed, ['a', 'b'])
})

test('a held claim drops its last hold when it holds again', () => {
  const gate = new EventTarget()
  let closed = 0
  const claim = menuClaim(() => closed++, gate)
  claim.hold()
  claim.hold()
  assert.equal(closed, 0)
  claimMenu(() => undefined, gate)
  assert.equal(closed, 1)
})

test('a dropped claim is left alone', () => {
  const gate = new EventTarget()
  let closed = 0
  const claim = menuClaim(() => closed++, gate)
  claim.hold()
  claim.drop()
  claimMenu(() => undefined, gate)
  assert.equal(closed, 0)
})
