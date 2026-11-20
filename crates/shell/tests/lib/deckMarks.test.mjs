// Highlights on a deck's slide (`features/canvas/lib/deckMarks.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { addMark, markAt, markBoxes, marksByPart, markOf, MAX_MARKS, readMarks, removeMark } from '../../src/features/canvas/lib/deckMarks.ts'

/** Lines a row apart, as `text` at each top. */
const rows = (...texts) => texts.map((text, i) => [0.1, 0.1 + i * 0.1, 0.5, 0.05, text])
const LINES = rows('Alpha beta', 'Gamma', 'Delta epsilon')
const END = Number.MAX_SAFE_INTEGER
/** One unit a character, as a monospaced font measures. */
const mono = (text) => text.length
const near = (a, b) => Math.abs(a - b) < 1e-9

describe('markOf', () => {
  test('marks part of one line', () => {
    assert.deepEqual(markOf(LINES, { line: 0, offset: 6 }, { line: 0, offset: 10 }), [0, 6, 0, 10])
  })

  test('runs in reading order whichever way the selection ran', () => {
    const forward = markOf(LINES, { line: 0, offset: 6 }, { line: 2, offset: 5 })
    assert.deepEqual(forward, [0, 6, 2, 5])
    assert.deepEqual(markOf(LINES, { line: 2, offset: 5 }, { line: 0, offset: 6 }), forward)
  })

  test('ends a selection past a line at its end', () => {
    assert.deepEqual(markOf(LINES, { line: 0, offset: 6 }, { line: 2, offset: END }), [0, 6, 2, 13])
  })

  test('leaves out the spaces at either end', () => {
    const lines = rows('Hello world  ', ' next')
    assert.deepEqual(markOf(lines, { line: 0, offset: 5 }, { line: 0, offset: 13 }), [0, 6, 0, 11])
    assert.deepEqual(markOf(lines, { line: 0, offset: 11 }, { line: 1, offset: 5 }), [1, 1, 1, 5])
  })

  test('leaves out a line the selection only touches', () => {
    assert.deepEqual(markOf(LINES, { line: 0, offset: 10 }, { line: 2, offset: 5 }), [1, 0, 2, 5])
    assert.deepEqual(markOf(LINES, { line: 0, offset: 0 }, { line: 1, offset: 0 }), [0, 0, 0, 10])
  })

  test('is nothing for an empty or blank selection', () => {
    assert.equal(markOf(LINES, { line: 0, offset: 3 }, { line: 0, offset: 3 }), null)
    assert.equal(markOf(rows('a   b'), { line: 0, offset: 1 }, { line: 0, offset: 4 }), null)
    assert.equal(markOf(LINES, { line: 0, offset: 10 }, { line: 1, offset: 0 }), null)
    assert.equal(markOf([], { line: 0, offset: 0 }, { line: 0, offset: 1 }), null)
  })
})

describe('addMark', () => {
  test('keeps marks in reading order', () => {
    assert.deepEqual(addMark([[2, 0, 2, 5]], [0, 0, 0, 5]), [
      [0, 0, 0, 5],
      [2, 0, 2, 5],
    ])
  })

  test('joins marks that overlap or touch', () => {
    assert.deepEqual(addMark([[0, 0, 0, 5], [1, 0, 1, 3]], [0, 3, 1, 1]), [[0, 0, 1, 3]])
    assert.deepEqual(addMark([[0, 0, 0, 5]], [0, 5, 0, 8]), [[0, 0, 0, 8]])
  })

  test('a mark inside another changes nothing', () => {
    assert.deepEqual(addMark([[0, 0, 1, 3]], [0, 2, 0, 4]), [[0, 0, 1, 3]])
  })

  test('adds nothing past the limit, but still joins', () => {
    const full = Array.from({ length: MAX_MARKS }, (_, i) => [i, 0, i, 1])
    assert.equal(addMark(full, [MAX_MARKS + 1, 0, MAX_MARKS + 1, 1]), full)
    assert.deepEqual(addMark(full, [0, 1, 0, 3])[0], [0, 0, 0, 3])
  })
})

describe('removeMark', () => {
  test('takes away the mark equal to the one given', () => {
    const marks = [
      [0, 0, 0, 5],
      [2, 0, 2, 5],
    ]
    assert.deepEqual(removeMark(marks, [2, 0, 2, 5]), [[0, 0, 0, 5]])
    assert.deepEqual(removeMark(marks, [1, 0, 1, 5]), marks)
  })
})

describe('readMarks', () => {
  test('keeps marks that fit the lines', () => {
    assert.deepEqual(readMarks([[0, 6, 2, 5]], LINES), [[0, 6, 2, 5]])
  })

  test('drops marks that do not', () => {
    const bad = [[0, 6, 3, 1], [0, 9, 0, 11], ['0', 1, 0, 3], [0, 1, 0], [0, 1.5, 0, 3], [1, 0, 0, 3], [0, 3, 0, 3], [-1, 0, 0, 2], 'junk', null]
    assert.deepEqual(readMarks(bad, LINES), [])
  })

  test('sorts and joins what was stored', () => {
    assert.deepEqual(readMarks([[2, 0, 2, 5], [0, 0, 0, 4], [0, 2, 0, 8]], LINES), [
      [0, 0, 0, 8],
      [2, 0, 2, 5],
    ])
  })

  test('is empty for anything else, and keeps at most the limit', () => {
    assert.deepEqual(readMarks('marks', LINES), [])
    assert.deepEqual(readMarks(undefined, LINES), [])
    const lines = rows(...Array.from({ length: 100 }, () => 'ab ab ab'))
    const many = lines.flatMap((_, n) => [[n, 0, n, 2], [n, 3, n, 5], [n, 6, n, 8]])
    assert.equal(readMarks(many, lines).length, MAX_MARKS)
  })
})

describe('markBoxes', () => {
  const lines = [
    [0.1, 0.2, 0.4, 0.05, 'abcdefghij'],
    [0.2, 0.3, 0.6, 0.05, 'klmno'],
  ]

  test('a box a line, as wide as the text marked on it', () => {
    const boxes = markBoxes(lines, [0, 5, 1, 2], mono)
    assert.equal(boxes.length, 2)
    const want = [
      { x: 0.3, y: 0.2, w: 0.2, h: 0.05 },
      { x: 0.2, y: 0.3, w: 0.24, h: 0.05 },
    ]
    boxes.forEach((box, i) => assert.ok(['x', 'y', 'w', 'h'].every((k) => near(box[k], want[i][k])), JSON.stringify(box)))
  })

  test('counts characters when the text measures nothing', () => {
    const [box] = markBoxes(lines, [0, 0, 0, 5], () => 0)
    assert.ok(near(box.x, 0.1) && near(box.w, 0.2), JSON.stringify(box))
  })
})

describe('markAt', () => {
  const lines = [
    [0.1, 0.2, 0.4, 0.05, 'abcdefghij'],
    [0.2, 0.3, 0.6, 0.05, 'klmno'],
  ]
  const marks = [
    [0, 0, 0, 5],
    [1, 0, 1, 5],
  ]

  test('finds the mark under a point', () => {
    assert.equal(markAt(lines, marks, { x: 0.5, y: 0.32 }, mono), 1)
    assert.equal(markAt(lines, marks, { x: 0.2, y: 0.22 }, mono), 0)
  })

  test('is -1 off every mark, beside one on its line too', () => {
    assert.equal(markAt(lines, marks, { x: 0.45, y: 0.22 }, mono), -1)
    assert.equal(markAt(lines, marks, { x: 0.5, y: 0.6 }, mono), -1)
  })
})

describe('marksByPart', () => {
  const box = (x, y, w, h) => ({ x, y, w, h })
  const close = (a, b) => ['x', 'y', 'w', 'h'].every((k) => near(a[k], b[k]))

  test('a box inside a part goes with it, placed in the part', () => {
    const { base, parts } = marksByPart([box(0.55, 0.6, 0.2, 0.05)], [{ at: [0.5, 0.5, 0.4, 0.2] }])
    assert.deepEqual(base, [])
    assert.ok(close(parts[0][0], box(0.125, 0.5, 0.5, 0.25)), JSON.stringify(parts))
  })

  test('a box outside every part, or only partly in one, stays with the slide', () => {
    const outside = box(0.1, 0.1, 0.2, 0.05)
    const across = box(0.4, 0.6, 0.2, 0.05)
    const { base, parts } = marksByPart([outside, across], [{ at: [0.5, 0.5, 0.4, 0.2] }])
    assert.deepEqual(base, [outside, across])
    assert.deepEqual(parts, [[]])
  })

  test('the smallest part holding a box takes it', () => {
    const { parts } = marksByPart([box(0.55, 0.6, 0.2, 0.05)], [{ at: [0, 0, 1, 1] }, { at: [0.5, 0.5, 0.4, 0.2] }])
    assert.equal(parts[0].length, 0)
    assert.equal(parts[1].length, 1)
  })

  test('a part much smaller than a box does not take it', () => {
    const { base, parts } = marksByPart([box(0.5, 0.5, 0.008, 0.005)], [{ at: [0.5, 0.5, 0.001, 0.001] }])
    assert.equal(base.length, 1)
    assert.equal(parts[0].length, 0)
  })

  test('a box just over a part’s edge still counts as inside', () => {
    const { parts } = marksByPart([box(0.495, 0.6, 0.2, 0.05)], [{ at: [0.5, 0.5, 0.4, 0.2] }])
    assert.equal(parts[0].length, 1)
  })
})
