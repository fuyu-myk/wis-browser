// Scrolling a palette row into view within its list only
// (`features/keyboard/lib/listScroll.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { revealInList } from '../../src/features/keyboard/lib/listScroll.ts'

// Boxes as `getBoundingClientRect` reports them, shifted by any transform.
const box = (top, height, scrollTop = 0) => ({
  scrollTop,
  getBoundingClientRect: () => ({ top, bottom: top + height }),
})

test('a row already in view leaves the list where it is', () => {
  const list = box(100, 300, 40)
  revealInList(list, box(150, 36))
  assert.equal(list.scrollTop, 40)
})

test('a row below the list scrolls it down just enough', () => {
  const list = box(100, 300, 40)
  revealInList(list, box(390, 36))
  assert.equal(list.scrollTop, 66)
})

test('a row above the list scrolls it up just enough', () => {
  const list = box(100, 300, 40)
  revealInList(list, box(80, 36))
  assert.equal(list.scrollTop, 20)
})

test('a panel still sliding in, with the row below the window, scrolls nothing', () => {
  const list = box(740, 300, 0)
  revealInList(list, box(790, 36))
  assert.equal(list.scrollTop, 0)
})

test('a part-pixel overhang scrolls a whole pixel further, never short', () => {
  const down = box(100, 300, 40)
  revealInList(down, box(364.5, 36))
  assert.equal(down.scrollTop, 41)
  const up = box(100, 300, 40)
  revealInList(up, box(99.5, 36))
  assert.equal(up.scrollTop, 39)
})
