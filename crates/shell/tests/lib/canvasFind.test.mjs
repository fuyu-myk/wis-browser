// Find on the canvas (`features/canvas/lib/canvasFind.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import * as canvas from '../../src/features/canvas/lib/canvas.ts'
import * as find from '../../src/features/canvas/lib/canvasFind.ts'

const note = (id, x, y, text, extra = {}) => ({ id, x, y, w: 200, text, ...extra })
const doc = (cards, edges = [], frames = []) => ({ ...canvas.emptyDoc(), cards, edges, frames })
const ids = (found) => found.map((f) => `${f.kind}:${f.id}`)

describe('the text a note is found by', () => {
  test('is what it reads, not its Markdown', () => {
    const text = '# Road**map**\n\n- [Plan](https://x.test) `v2`\n\n> quoted _bit_\n\n| A | B |\n| - | - |\n| c | d |'
    const plain = find.plainText(text)
    for (const read of ['Roadmap', 'Plan v2', 'quoted bit', 'c d']) assert.ok(plain.includes(read), read)
    for (const symbol of ['#', '**', '](', '`', '>', '|']) assert.ok(!plain.includes(symbol), symbol)
  })
})

describe('what a query finds', () => {
  const board = doc(
    [
      note('low', 0, 500, 'The roadmap, again'),
      note('top', 300, 0, 'Q3 **Roadmap**'),
      note('pic', 600, 0, 'roadmap.png', { kind: 'image', h: 100, image: { id: 'a'.repeat(32), w: 1, h: 1 } }),
      note('code', 0, 900, '<p>roadmap</p>', { kind: 'html', h: 200 }),
      note('none', 900, 0, 'Nothing here'),
    ],
    [
      { id: 'e', from: 'top', to: 'none', label: 'Roadmap link' },
      { id: 'quiet', from: 'low', to: 'top' },
    ],
    [{ id: 'f', x: -50, y: -50, w: 100, h: 100, title: 'Roadmaps' }],
  )

  test('notes, image names, frame titles and arrow labels, in reading order', () => {
    assert.deepEqual(ids(find.findOnCanvas(board, 'roadmap', false)), [
      'frame:f',
      'card:top',
      'card:pic',
      'edge:e',
      'card:low',
    ])
  })

  test('HTML cards only when asked', () => {
    assert.ok(ids(find.findOnCanvas(board, 'roadmap', true)).includes('card:code'))
    assert.ok(!ids(find.findOnCanvas(board, 'roadmap', false)).includes('card:code'))
  })

  test('ignores case and accents', () => {
    const accents = doc([note('a', 0, 0, 'Café Crème')])
    assert.deepEqual(ids(find.findOnCanvas(accents, 'cafe CREME', false)), ['card:a'])
    assert.deepEqual(ids(find.findOnCanvas(accents, 'CRÈME', false)), ['card:a'])
  })

  test('a blank query finds nothing', () => {
    assert.deepEqual(find.findOnCanvas(board, '', false), [])
    assert.deepEqual(find.findOnCanvas(board, '   ', false), [])
  })

  test('an arrow whose card is gone is not found', () => {
    const broken = doc([note('a', 0, 0, 'x')], [{ id: 'e', from: 'a', to: 'gone', label: 'roadmap' }])
    assert.deepEqual(find.findOnCanvas(broken, 'roadmap', false), [])
  })
})

describe('where a match is', () => {
  const board = doc(
    [note('a', 0, 0, 'A'), note('b', 400, 0, 'B')],
    [{ id: 'e', from: 'a', to: 'b', label: 'x' }],
    [{ id: 'f', x: -100, y: -100, w: 900, h: 400, title: 'F' }],
  )
  const boxOf = (c) => ({ x: c.x, y: c.y, w: c.w, h: 100 })

  test('a card is its box, a frame itself, an arrow its two cards', () => {
    assert.deepEqual(find.foundBoxes(board, boxOf, { kind: 'card', id: 'b' }), [{ x: 400, y: 0, w: 200, h: 100 }])
    assert.deepEqual(find.foundBoxes(board, boxOf, { kind: 'frame', id: 'f' }), [board.frames[0]])
    assert.equal(find.foundBoxes(board, boxOf, { kind: 'edge', id: 'e' }).length, 2)
  })
})
