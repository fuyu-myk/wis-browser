// The workspace picker's scrolling strip (`features/workspaces/lib/strip.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { pageStep, revealDelta, stripEdges } from '../../src/features/workspaces/lib/strip.ts'

test('a strip that fits has both arrows at their ends', () => {
  assert.deepEqual(stripEdges(0, 120, 120), { atStart: true, atEnd: true })
})

test('scrolled to the start only the forward arrow works, and the reverse at the end', () => {
  assert.deepEqual(stripEdges(0, 300, 120), { atStart: true, atEnd: false })
  assert.deepEqual(stripEdges(90, 300, 120), { atStart: false, atEnd: false })
  assert.deepEqual(stripEdges(180, 300, 120), { atStart: false, atEnd: true })
})

test('a part-pixel short of an end still counts as the end', () => {
  assert.deepEqual(stripEdges(0.5, 300, 120), { atStart: true, atEnd: false })
  assert.deepEqual(stripEdges(179.5, 300, 120), { atStart: false, atEnd: true })
})

test('an arrow scrolls a view less one item, so the edge item stays in sight', () => {
  assert.equal(pageStep(150, 30), 120)
  assert.equal(pageStep(40, 30), 30)
})

test('an item already in view needs no scroll', () => {
  assert.equal(revealDelta(0, 120, 30, 60), 0)
})

test('an item past either end scrolls just far enough, never short', () => {
  assert.equal(revealDelta(0, 120, 110, 140), 20)
  assert.equal(revealDelta(60, 180, 40.5, 70.5), -20)
  assert.equal(revealDelta(0, 120, 100.5, 120.5), 1)
})

test('a faded edge counts as out of view, so a revealed item clears the fade', () => {
  assert.equal(revealDelta(0, 120, 100, 115, 12), 7)
  assert.equal(revealDelta(60, 180, 62, 92, 12), -10)
  assert.equal(revealDelta(0, 120, 30, 60, 12), 0)
})
