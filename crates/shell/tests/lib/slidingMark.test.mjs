// Where the shared selection highlight goes next (`lib/slidingMark.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { NO_MARK, nextMark } from '../../src/lib/slidingMark.ts'

const at = (x, y = 0) => ({ x, y, width: 30, height: 30 })

test('the first selection fades in where it is, without sliding', () => {
  assert.deepEqual(nextMark(NO_MARK, at(40), true), { box: at(40), shown: true, glide: false })
})

test('a new selection slides across from the old one', () => {
  const shown = nextMark(NO_MARK, at(40), true)
  assert.deepEqual(nextMark(shown, at(76, 36), true), {
    box: at(76, 36),
    shown: true,
    glide: true,
  })
})

test('losing the selection fades out in place', () => {
  const shown = nextMark(NO_MARK, at(40), true)
  assert.deepEqual(nextMark(shown, null, true), { box: at(40), shown: false, glide: false })
})

test('selecting again after fading out fades in at the new item, without sliding', () => {
  const gone = nextMark(nextMark(NO_MARK, at(40), true), null, true)
  assert.deepEqual(nextMark(gone, at(112), true), { box: at(112), shown: true, glide: false })
})

test('a layout change follows the item at once instead of sliding', () => {
  const shown = nextMark(NO_MARK, at(40), true)
  assert.deepEqual(nextMark(shown, at(44), false), { box: at(44), shown: true, glide: false })
})

test('nothing changed keeps the same mark, so nothing re-renders', () => {
  const shown = nextMark(NO_MARK, at(40), true)
  assert.equal(nextMark(shown, at(40), false), shown)
  assert.equal(nextMark(NO_MARK, null, true), NO_MARK)
  const gone = nextMark(shown, null, true)
  assert.equal(nextMark(gone, null, false), gone)
})

test('a layout change after a slide jumps, so the next resize never slides', () => {
  const slid = nextMark(nextMark(NO_MARK, at(40), true), at(76), true)
  assert.equal(slid.glide, true)
  assert.deepEqual(nextMark(slid, at(80), false), { box: at(80), shown: true, glide: false })
})

test('reselecting an item that has not moved keeps the same mark', () => {
  const shown = nextMark(NO_MARK, at(40), true)
  assert.equal(nextMark(shown, at(40), true), shown)
})
