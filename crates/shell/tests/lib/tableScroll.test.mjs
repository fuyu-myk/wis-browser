// Scrolling a table card's body by key and to a found cell (`features/canvas/lib/tableScroll.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { TABLE_ROW } from '../../src/features/canvas/lib/canvasTable.ts'
import * as scroll from '../../src/features/canvas/lib/tableScroll.ts'

const widths = [100, 50, 200]
const body = (top, left) => ({ scrollTop: top, scrollLeft: left, clientWidth: 200, clientHeight: 96, scrollWidth: 350, scrollHeight: 480 })
const key = (top, left, k) => scroll.keyScroll(widths, body(top, left), k)

describe('a key on a selected table', () => {
  test('moves a row up or down, landing on a row', () => {
    assert.deepEqual(key(30, 120, 'down'), { top: 2 * TABLE_ROW, left: 120 })
    assert.deepEqual(key(30, 120, 'up'), { top: TABLE_ROW, left: 120 })
    assert.deepEqual(key(48, 120, 'up'), { top: TABLE_ROW, left: 120 })
    assert.deepEqual(key(0, 0, 'up'), { top: 0, left: 0 })
  })

  test('moves a column left or right', () => {
    assert.deepEqual(key(30, 120, 'right'), { top: 30, left: 150 })
    assert.deepEqual(key(30, 120, 'left'), { top: 30, left: 100 })
    assert.deepEqual(key(30, 100, 'left'), { top: 30, left: 0 })
    assert.deepEqual(key(30, 0, 'right'), { top: 30, left: 100 })
  })

  test('pages by the body less a row, and goes to the top or the bottom', () => {
    assert.deepEqual(key(30, 120, 'PageDown'), { top: 30 + 96 - TABLE_ROW, left: 120 })
    assert.deepEqual(key(30, 120, 'PageUp'), { top: 0, left: 120 })
    assert.deepEqual(key(30, 120, 'Home'), { top: 0, left: 120 })
    assert.deepEqual(key(30, 120, 'End'), { top: 480 - 96, left: 120 })
  })

  test('stays inside what can be scrolled', () => {
    assert.deepEqual(key(384, 150, 'down'), { top: 384, left: 150 })
    assert.deepEqual(key(384, 150, 'right'), { top: 384, left: 150 })
    assert.deepEqual(key(380, 150, 'PageDown'), { top: 384, left: 150 })
  })

  test('stays put across a sheet without columns', () => {
    assert.deepEqual(scroll.keyScroll([], body(30, 50), 'right'), { top: 30, left: 50 })
  })

  test('pages at least a row in a body shorter than two', () => {
    const short = { ...body(0, 0), clientHeight: 30 }
    assert.deepEqual(scroll.keyScroll(widths, short, 'PageDown'), { top: TABLE_ROW, left: 0 })
  })
})

describe('going to a found cell', () => {
  test('leaves the body where it is when the cell shows whole', () => {
    assert.deepEqual(scroll.revealCell(body(24, 100), { x: 100, y: 48, w: 50, h: TABLE_ROW }), { top: 24, left: 100 })
    assert.deepEqual(scroll.revealCell(body(24, 100), { x: 250, y: 96, w: 50, h: TABLE_ROW }), { top: 24, left: 100 })
  })

  test('centres a cell out of view', () => {
    assert.deepEqual(scroll.revealCell(body(0, 0), { x: 150, y: 240, w: 200, h: TABLE_ROW }), {
      top: 240 + TABLE_ROW / 2 - 48,
      left: 150,
    })
  })

  test('stays inside what can be scrolled', () => {
    assert.deepEqual(scroll.revealCell(body(100, 100), { x: 0, y: 0, w: 100, h: TABLE_ROW }), { top: 0, left: 0 })
    assert.deepEqual(scroll.revealCell(body(0, 0), { x: 150, y: 470, w: 200, h: TABLE_ROW }), { top: 384, left: 150 })
  })

  test('scrolls only across for the header row', () => {
    assert.deepEqual(scroll.revealCell(body(200, 0), { x: 150, y: 200, w: 200, h: 0 }), { top: 200, left: 150 })
  })
})
