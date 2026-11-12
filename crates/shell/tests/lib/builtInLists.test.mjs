// The built-in filter lists Settings shows (`features/privacy/lib/builtInLists.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { builtInLists } from '../../src/features/privacy/lib/builtInLists.ts'

const names = (extraProtection) => builtInLists(extraProtection).map((list) => list.name)

test('every tier lists Peter Lowe’s list with the engine’s own', () => {
  assert.deepEqual(names(false), ['EasyPrivacy', 'EasyList', 'Peter Lowe’s list', 'uBO scriptlets'])
})

test('extra protection adds HaGeZi Light', () => {
  assert.deepEqual(names(true), [
    'EasyPrivacy',
    'EasyList',
    'Peter Lowe’s list',
    'HaGeZi Light',
    'uBO scriptlets',
  ])
})

test('each list says what it holds', () => {
  for (const list of builtInLists(true)) {
    assert.ok(list.detail.length > 0, list.name)
  }
})
