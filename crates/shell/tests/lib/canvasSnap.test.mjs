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
    assert.deepEqual(snap.snapMove(box(250, 150, 100, 50), [plan], 6), { dx: 0, dy: 0, guides: [], gaps: [] })
  })

  test('one guide covers every item on the same line', () => {
    const below = box(0, 600, 120, 40)
    const moved = snap.snapMove(box(2, 300, 80, 40), [plan, below], 6)
    assert.equal(moved.dx, -2)
    assert.deepEqual(moved.guides, [{ axis: 'x', at: 0, from: 0, to: 640 }])
  })
})

describe('equal spacing', () => {
  const left = box(0, 0, 100, 50)
  const right = box(300, 0, 100, 50)

  test('centres a card between its neighbours, marking both gaps', () => {
    const moved = snap.snapMove(box(147, 0, 100, 50), [left, right], 6)
    assert.equal(moved.dx, 3)
    assert.deepEqual(moved.gaps, [
      { axis: 'x', from: 100, to: 150, lo: 0, hi: 50 },
      { axis: 'x', from: 250, to: 300, lo: 0, hi: 50 },
    ])
  })

  test('repeats a gap the row already has', () => {
    const near = box(150, 0, 100, 50)
    const moved = snap.snapMove(box(303, 10, 100, 50), [left, near], 6)
    assert.equal(moved.dx, -3, 'the same 50 after the last card')
    assert.deepEqual(
      moved.gaps.map((g) => [g.from, g.to]),
      [
        [250, 300],
        [100, 150],
      ],
    )
  })

  test('works down a column too', () => {
    const top = box(0, 0, 100, 40)
    const middle = box(0, 70, 100, 40)
    const moved = snap.snapMove(box(5, 142, 100, 40), [top, middle], 6)
    assert.equal(moved.dy, -2, 'the same 30 below the middle card')
    assert.deepEqual(
      moved.gaps.map((g) => [g.axis, g.from, g.to]),
      [
        ['y', 110, 140],
        ['y', 40, 70],
      ],
    )
  })

  test('a frame counts by its edge, not the cards nested in it', () => {
    const frame = box(0, -50, 1000, 200)
    const nested = box(100, 0, 100, 50)
    const after = box(1100, 0, 100, 50)
    const moved = snap.snapMove(box(1296, 0, 100, 50), [frame, nested, after], 6)
    assert.equal(moved.dx, 4, 'the 100 between the frame and the card after it')
    assert.deepEqual(
      moved.gaps.map((g) => [g.from, g.to]),
      [
        [1200, 1300],
        [1000, 1100],
      ],
    )
  })

  test('inside a frame, the cards in it set the spacing', () => {
    const frame = box(0, -50, 1000, 200)
    const moved = snap.snapMove(box(497, 0, 100, 50), [frame, box(100, 0, 100, 50), box(300, 0, 100, 50)], 6)
    assert.equal(moved.dx, 3)
    assert.deepEqual(
      moved.gaps.map((g) => [g.from, g.to]),
      [
        [400, 500],
        [200, 300],
      ],
    )
  })

  test('a repeated gap never lands it on another item', () => {
    const items = [box(0, 0, 100, 50), box(200, 0, 100, 50), box(420, 0, 100, 50)]
    assert.equal(snap.snapMove(box(395, 0, 100, 50), items, 6).dx, 0)
  })

  test('only the run of even gaps next to it is marked', () => {
    const items = [box(0, 0, 100, 50), box(124, 0, 100, 50), box(400, 0, 100, 50), box(524, 0, 100, 50)]
    const moved = snap.snapMove(box(650, 0, 100, 50), items, 6)
    assert.equal(moved.dx, -2)
    assert.deepEqual(
      moved.gaps.map((g) => [g.from, g.to]),
      [
        [624, 648],
        [500, 524],
      ],
    )
  })

  test('only items in line with it count', () => {
    const elsewhere = box(150, 500, 100, 50)
    const moved = snap.snapMove(box(303, 0, 100, 50), [left, elsewhere], 6)
    assert.equal(moved.dx, 0)
    assert.deepEqual(moved.gaps, [])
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
