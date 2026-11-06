// Which way a wheel gesture over a card goes: a code block or table that can
// scroll sideways, or the canvas (`features/canvas/lib/canvasWheel.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { gestureLatch, scrolledTo, scrollsBlock } from '../../src/features/canvas/lib/canvasWheel.ts'

describe('a swipe over a code block', () => {
  test('a sideways swipe scrolls a block with room that way', () => {
    assert.equal(scrollsBlock(12, 2, { left: 0, room: 300 }), true)
    assert.equal(scrollsBlock(-12, 2, { left: 40, room: 300 }), true)
  })

  test('a mostly vertical swipe pans the canvas', () => {
    assert.equal(scrollsBlock(4, 9, { left: 0, room: 300 }), false)
    assert.equal(scrollsBlock(6, -6, { left: 0, room: 300 }), false)
  })

  test('a block at its end in the swipe direction leaves it to the canvas', () => {
    assert.equal(scrollsBlock(-12, 0, { left: 0, room: 300 }), false)
    assert.equal(scrollsBlock(12, 0, { left: 300, room: 300 }), false)
  })

  test('a fractional scroll position within a pixel of the end counts as the end', () => {
    assert.equal(scrollsBlock(12, 0, { left: 299.5, room: 300 }), false)
    assert.equal(scrollsBlock(-12, 0, { left: 0.5, room: 300 }), false)
  })

  test('a block that fits pans the canvas', () => {
    assert.equal(scrollsBlock(12, 0, { left: 0, room: 0 }), false)
  })
})

describe('where a swipe leaves a block', () => {
  test('content follows the fingers at any zoom', () => {
    assert.equal(scrolledTo({ left: 0, room: 300 }, 40, 2), 20)
  })

  test('sub-pixel steps at high zoom add up instead of rounding away', () => {
    let at = { left: 0, room: 300 }
    for (let i = 0; i < 20; i += 1) at = { ...at, left: scrolledTo(at, 1, 4) }
    assert.equal(at.left, 5)
  })

  test('the position stays inside the block', () => {
    assert.equal(scrolledTo({ left: 290, room: 300 }, 40, 1), 300)
    assert.equal(scrolledTo({ left: 10, room: 300 }, -40, 1), 0)
  })
})

describe('the gesture latch', () => {
  test('the first event picks the target and the rest of the gesture keeps it', () => {
    const latch = gestureLatch(200)
    let picks = 0
    const pick = (value) => () => {
      picks += 1
      return value
    }
    assert.equal(latch(0, pick('block')), 'block')
    assert.equal(latch(16, pick(null)), 'block')
    assert.equal(latch(150, pick(null)), 'block')
    assert.equal(picks, 1)
  })

  test('a pause longer than the gap starts a new gesture', () => {
    const latch = gestureLatch(200)
    assert.equal(latch(0, () => 'block'), 'block')
    assert.equal(latch(201, () => null), null)
    assert.equal(latch(300, () => 'other'), null)
  })

  test('momentum keeps the gesture alive past the gap from its start', () => {
    const latch = gestureLatch(200)
    assert.equal(latch(0, () => null), null)
    for (let t = 16; t <= 1000; t += 16) assert.equal(latch(t, () => 'block'), null)
  })
})
