// Whether the cursor is still on the hovered tab row (`features/tabs/lib/hoverCursor.ts`),
// read from the window rather than from pointer events, which a quick exit can drop.

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { cursorOnRow } from '../../src/features/tabs/lib/hoverCursor.ts'

const ROW = { left: 10, top: 100, right: 230, bottom: 132 }

test('a cursor inside the row, or on its edge, is on it', () => {
  assert.equal(cursorOnRow(ROW, [120, 116]), true)
  assert.equal(cursorOnRow(ROW, [10, 100]), true)
  assert.equal(cursorOnRow(ROW, [230, 132]), true)
})

test('a cursor past any side of the row is off it', () => {
  assert.equal(cursorOnRow(ROW, [231, 116]), false)
  assert.equal(cursorOnRow(ROW, [9, 116]), false)
  assert.equal(cursorOnRow(ROW, [120, 99]), false)
  assert.equal(cursorOnRow(ROW, [120, 133]), false)
})

test('with no reading, as off macOS, the row keeps the cursor', () => {
  assert.equal(cursorOnRow(ROW, null), true)
})
