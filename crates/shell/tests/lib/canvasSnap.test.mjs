// Snapping to other items' edges and middles (`features/canvas/lib/canvasSnap.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import * as snap from '../../src/features/canvas/lib/canvasSnap.ts'

const box = (x, y, w, h) => ({ x, y, w, h })
const plan = box(0, 0, 200, 100)
const risks = box(400, 300, 200, 100)

describe('a move', () => {
  test('lines an edge up with a nearby edge, and shows where', () => {
    const moved = snap.snapMove(box(403, 150, 90, 50), [plan, risks], 6)
    assert.equal(moved.dx, -3)
    assert.equal(moved.dy, 0)
    assert.deepEqual(moved.guides, [{ axis: 'x', at: 400, from: 150, to: 400 }])
  })

  test('lines middles up too', () => {
    const moved = snap.snapMove(box(52, 150, 100, 50), [plan], 6)
    assert.equal(moved.dx, -2, 'its middle 102 meets the middle 100')
    assert.deepEqual(moved.guides, [{ axis: 'x', at: 100, from: 0, to: 200 }])
  })

  test('snaps each way on its own, taking the nearest line', () => {
    const moved = snap.snapMove(box(197, 104, 100, 50), [plan], 6)
    assert.equal(moved.dx, 3, 'left edge to the right edge')
    assert.equal(moved.dy, -4, 'top edge to the bottom edge')
    assert.deepEqual(
      moved.guides.map((g) => [g.axis, g.at]),
      [
        ['x', 200],
        ['y', 100],
      ],
    )
  })

  test('stays put out of reach', () => {
    assert.deepEqual(snap.snapMove(box(250, 150, 100, 50), [plan], 6), { dx: 0, dy: 0, guides: [] })
  })

  test('one guide covers every item on the same line', () => {
    const below = box(0, 600, 120, 40)
    const moved = snap.snapMove(box(2, 300, 80, 40), [plan, below], 6)
    assert.equal(moved.dx, -2)
    assert.deepEqual(moved.guides, [{ axis: 'x', at: 0, from: 0, to: 640 }])
  })
})

describe('a resize', () => {
  test('brings the dragged edges to nearby lines, and shows only those', () => {
    const sized = snap.snapResize(box(0, 300, 196, 97), [plan, risks], 6, { x: true, y: true })
    assert.equal(sized.dw, 4, 'right edge 196 to 200')
    assert.equal(sized.dh, 3, 'bottom edge 397 to 400')
    assert.deepEqual(sized.guides, [
      { axis: 'x', at: 200, from: 0, to: 400 },
      { axis: 'y', at: 400, from: 0, to: 600 },
    ])
  })

  test('guides come from the size the item ends at', () => {
    assert.deepEqual(snap.edgeGuides(box(0, 300, 205, 100), [plan], { x: true, y: true }), [])
    assert.deepEqual(snap.edgeGuides(box(0, 300, 200, 100), [plan], { x: true, y: false }), [
      { axis: 'x', at: 200, from: 0, to: 400 },
    ])
  })

  test('a side that follows its content does not snap', () => {
    const sized = snap.snapResize(box(0, 300, 196, 97), [plan, risks], 6, { x: true, y: false })
    assert.equal(sized.dh, 0)
    assert.deepEqual(
      sized.guides.map((g) => g.axis),
      ['x'],
    )
  })
})
