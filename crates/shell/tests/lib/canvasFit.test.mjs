// How a card set to fit its content grows (`features/canvas/lib/canvasFit.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { FREE_GUARD, growth, readSizeReport } from '../../src/features/canvas/lib/canvasFit.ts'

const report = (w, h, vw = 478, vh = 318) => ({ w, h, vw, vh })

describe('size reports from an HTML card', () => {
  test('a well-formed report reads as its numbers', () => {
    assert.deepEqual(readSizeReport({ wisCard: 'size', w: 600, h: 900, vw: 478, vh: 318 }), report(600, 900))
  })

  test('anything else is not a report', () => {
    assert.equal(readSizeReport(null), null)
    assert.equal(readSizeReport('size'), null)
    assert.equal(readSizeReport({ wisCard: 'escape' }), null)
    assert.equal(readSizeReport({ wisCard: 'size', w: '600', h: 900, vw: 478, vh: 318 }), null)
    assert.equal(readSizeReport({ wisCard: 'size', w: Number.NaN, h: 900, vw: 478, vh: 318 }), null)
    assert.equal(readSizeReport({ wisCard: 'size', w: 600, h: Infinity, vw: 478, vh: 318 }), null)
    assert.equal(readSizeReport({ wisCard: 'size', w: -1, h: 900, vw: 478, vh: 318 }), null)
  })

  test('a frame with no room to lay out in, such as a hidden one, is ignored', () => {
    assert.equal(readSizeReport({ wisCard: 'size', w: 600, h: 900, vw: 0, vh: 318 }), null)
    assert.equal(readSizeReport({ wisCard: 'size', w: 600, h: 900, vw: 478, vh: 0 }), null)
  })
})

describe('growing to fit', () => {
  test('content larger than the frame grows the card by the overflow, rounded up', () => {
    const { dw, dh } = growth(report(600.4, 900), FREE_GUARD)
    assert.deepEqual([dw, dh], [123, 582])
  })

  test('content that fits grows nothing', () => {
    const { dw, dh } = growth(report(478, 318), FREE_GUARD)
    assert.deepEqual([dw, dh], [0, 0])
  })

  test('content that follows the frame grows it once, then stops', () => {
    const first = growth(report(478, 334), FREE_GUARD)
    assert.equal(first.dh, 16)
    const after = growth(report(478, 350, 478, 334), first.guard)
    assert.equal(after.dh, 0)
    const later = growth(report(478, 400, 478, 334), after.guard)
    assert.equal(later.dh, 0, 'that side stays as it is from then on')
  })

  test('content that keeps growing by itself keeps growing the card', () => {
    const first = growth(report(478, 348), FREE_GUARD)
    assert.equal(first.dh, 30)
    const settled = growth(report(478, 348, 478, 348), first.guard)
    assert.equal(settled.dh, 0)
    const more = growth(report(478, 378, 478, 348), settled.guard)
    assert.equal(more.dh, 30, 'the frame did not change size, so this is the content')
    const resized = growth(report(478, 378, 478, 378), more.guard)
    assert.equal(resized.dh, 0)
    const again = growth(report(478, 408, 478, 378), resized.guard)
    assert.equal(again.dh, 30)
  })

  test('the two sides are judged apart', () => {
    const first = growth(report(500, 334), FREE_GUARD)
    const after = growth(report(500, 350, 500, 334), first.guard)
    assert.deepEqual([after.dw, after.dh], [0, 0])
    const wider = growth(report(560, 350, 500, 334), after.guard)
    assert.deepEqual([wider.dw, wider.dh], [60, 0])
  })
})
