// Zoom to fit and the glide between views (`features/canvas/lib/canvasZoom.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import * as canvas from '../../src/features/canvas/lib/canvas.ts'
import * as zoom from '../../src/features/canvas/lib/canvasZoom.ts'

const [W, H] = [1200, 800]
const near = (actual, expected) =>
  Object.entries(expected).forEach(([key, value]) => assert.ok(Math.abs(actual[key] - value) < 1e-9, `${key}: ${actual[key]}`))

describe('a fit', () => {
  test('shows the box whole and centred, inside the margin', () => {
    const box = { x: 0, y: 0, w: 2 * (W - 2 * zoom.FIT_MARGIN), h: 1000 }
    near(zoom.viewToFit(box, W, H), { x: zoom.FIT_MARGIN, y: H / 2 - 250, k: 0.5 })
  })

  test('never zooms in past 100%', () => {
    near(zoom.viewToFit({ x: 100, y: 100, w: 50, h: 50 }, W, H), { x: W / 2 - 125, y: H / 2 - 125, k: 1 })
  })

  test('never zooms out past the canvas limit', () => {
    assert.equal(zoom.viewToFit({ x: 0, y: 0, w: 1e7, h: 10 }, W, H).k, canvas.MIN_ZOOM)
  })

  test('copes with a viewport smaller than its margins', () => {
    const view = zoom.viewToFit({ x: 0, y: 0, w: 100, h: 100 }, 40, 40)
    assert.ok(Number.isFinite(view.x) && view.k >= canvas.MIN_ZOOM)
  })
})

describe('a glide', () => {
  const from = { x: 0, y: 0, k: 1 }
  const to = zoom.viewToFit({ x: 4000, y: 2000, w: 4000, h: 1000 }, W, H)

  test('starts where the view is and ends exactly at the fit', () => {
    near(zoom.viewBetween(from, to, 0, W, H), from)
    assert.deepEqual(zoom.viewBetween(from, to, 1, W, H), to)
  })

  test('changes the zoom evenly in scale and moves the centre straight', () => {
    const mid = zoom.viewBetween(from, { x: 0, y: 0, k: 0.25 }, 0.5, W, H)
    assert.ok(Math.abs(mid.k - 0.5) < 1e-9)
    const centre = (v) => ({ x: (W / 2 - v.x) / v.k, y: (H / 2 - v.y) / v.k })
    const halfway = zoom.viewBetween(from, to, 0.5, W, H)
    const [a, b, c] = [centre(from), centre(to), centre(halfway)]
    near(c, { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 })
  })

  test('eases out, quick then settling', () => {
    assert.equal(zoom.easeOut(0), 0)
    assert.equal(zoom.easeOut(1), 1)
    assert.ok(zoom.easeOut(0.5) > 0.5)
  })
})

describe('what a fit shows', () => {
  const card = (id, x, y) => ({ id, x, y, w: 200, text: id })
  const board = {
    ...canvas.emptyDoc(),
    cards: [card('a', 0, 0), card('b', 400, 0), card('c', 0, 900)],
    edges: [{ id: 'e', from: 'a', to: 'b' }],
    frames: [{ id: 'f', x: -100, y: -100, w: 900, h: 400, title: 'F' }],
  }
  const boxOf = (c) => ({ x: c.x, y: c.y, w: c.w, h: 100 })
  const span = (boxes) => canvas.frameAround(boxes, 0)

  test('everything is every card and frame', () => {
    assert.deepEqual(span(zoom.contentBoxes(board, boxOf)), { x: -100, y: -100, w: 900, h: 1100 })
  })

  test('the selection is the selected cards', () => {
    const boxes = zoom.chosenBoxes(board, boxOf, new Set(['b', 'c']), null)
    assert.deepEqual(span(boxes), { x: 0, y: 0, w: 600, h: 1000 })
  })

  test('a picked frame is the frame, a picked arrow its two cards', () => {
    assert.deepEqual(zoom.chosenBoxes(board, boxOf, new Set(), { kind: 'frame', id: 'f' }), [board.frames[0]])
    const ends = zoom.chosenBoxes(board, boxOf, new Set(), { kind: 'edge', id: 'e' })
    assert.deepEqual(span(ends), { x: 0, y: 0, w: 600, h: 100 })
  })

  test('nothing chosen is nothing, and nothing has no fit', () => {
    assert.deepEqual(zoom.chosenBoxes(board, boxOf, new Set(), null), [])
    assert.equal(zoom.fitBoxes([], W, H), null)
    assert.equal(zoom.fitBoxes([{ x: 0, y: 0, w: 100, h: 100 }], 0, 0), null, 'a hidden canvas')
    near(zoom.fitBoxes([{ x: 0, y: 0, w: 100, h: 100 }], W, H), { x: W / 2 - 50, y: H / 2 - 50, k: 1 })
  })
})

describe('whether a card can be read where it is', () => {
  const box = { x: 100, y: 100, w: 400, h: 300 }

  test('yes when it shows whole at a readable zoom', () => {
    assert.equal(zoom.readable(box, { x: 0, y: 0, k: 1 }, W, H), true)
    assert.equal(zoom.readable(box, { x: 0, y: 0, k: zoom.READ_ZOOM }, W, H), true)
  })

  test('no when part of it is off screen', () => {
    assert.equal(zoom.readable(box, { x: -150, y: 0, k: 1 }, W, H), false)
    assert.equal(zoom.readable(box, { x: 0, y: 600, k: 1 }, W, H), false)
  })

  test('no when it is too small to read but would fit larger', () => {
    assert.equal(zoom.readable(box, { x: 0, y: 0, k: 0.3 }, W, H), false)
  })

  test('yes for a card too big to read whole, once fitted', () => {
    const big = { x: 0, y: 0, w: 4000, h: 3000 }
    assert.equal(zoom.readable(big, zoom.viewToFit(big, W, H), W, H), true)
  })
})
