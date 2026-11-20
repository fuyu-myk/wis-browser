// Copying, cutting, pasting and duplicating canvas items (`features/canvas/lib/canvasCopy.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import * as canvas from '../../src/features/canvas/lib/canvas.ts'
import * as copy from '../../src/features/canvas/lib/canvasCopy.ts'

const ids = () => {
  let n = 0
  return () => `n${++n}`
}

const note = (id, x, y, text = id, extra = {}) => ({ id, x, y, w: 200, text, ...extra })
const height = () => 100

function doc(cards, edges = [], frames = []) {
  return { ...canvas.emptyDoc(), cards, edges, frames }
}

const board = doc(
  [note('a', 0, 0, '# A'), note('b', 300, 0, 'B'), note('c', 600, 0, 'C', { group: 'g' })],
  [
    { id: 'e1', from: 'a', to: 'b' },
    { id: 'e2', from: 'b', to: 'c' },
  ],
  [{ id: 'f', x: -40, y: -40, w: 580, h: 200, title: 'Frame' }],
)

describe('what a copy takes', () => {
  test('the chosen cards and only the arrows between them', () => {
    const clip = copy.clipOf(board, new Set(['a', 'b']))
    assert.deepEqual(
      clip.cards.map((c) => c.id),
      ['a', 'b'],
    )
    assert.deepEqual(
      clip.edges.map((e) => e.id),
      ['e1'],
    )
    assert.deepEqual(clip.frames, [])
  })

  test('nothing chosen takes nothing', () => {
    assert.equal(copy.clipOf(board, new Set()), null)
  })

  test('a frame takes the cards and frames inside it', () => {
    const boxes = board.cards.map((c) => ({ x: c.x, y: c.y, w: c.w, h: 100, id: c.id }))
    const inside = copy.frameContents(board, board.frames[0], boxes)
    assert.deepEqual([...inside.cards].sort(), ['a', 'b'])
    assert.deepEqual([...inside.frames], ['f'])
  })

  test('a frame holding one card of a group takes the whole group', () => {
    const g = { group: 'g' }
    const grouped = doc([note('a', 0, 0, 'A', g), note('b', 900, 0, 'B', g)], [], board.frames)
    const boxes = grouped.cards.map((c) => ({ x: c.x, y: c.y, w: c.w, h: 100, id: c.id }))
    const inside = copy.frameContents(grouped, grouped.frames[0], boxes)
    assert.deepEqual([...inside.cards].sort(), ['a', 'b'])
  })
})

describe('the clipboard forms', () => {
  test('other apps get the notes as Markdown in reading order', () => {
    const clip = copy.clipOf(
      doc([
        note('low', 0, 400, 'Second'),
        note('top', 300, 0, '# First'),
        { ...note('h', 0, 0, '<p>x</p>'), kind: 'html', h: 200 },
        {
          ...note('i', 0, 0, 'pic.png'),
          kind: 'image',
          h: 100,
          image: { id: 'a'.repeat(32), w: 10, h: 10 },
        },
      ]),
      new Set(['low', 'top', 'h', 'i']),
    )
    assert.equal(copy.clipText(clip), '# First\n\nSecond')
  })

  test('a copy of only images and HTML cards gives other apps no text', () => {
    const html = { ...note('h', 0, 0, '<p>x</p>'), kind: 'html', h: 200 }
    const clip = copy.clipOf(doc([html]), new Set(['h']))
    assert.equal(copy.clipText(clip), '')
  })

  test('a clip survives the clipboard', () => {
    const clip = copy.clipOf(board, new Set(['a', 'b']), new Set(['f']))
    assert.deepEqual(copy.readClip(copy.writeClip(clip)), clip)
  })

  test('anything else on the clipboard is not a clip', () => {
    assert.equal(copy.readClip('not json'), null)
    assert.equal(copy.readClip('{"version":1,"cards":[]}'), null)
  })

  test('arrows to cards the clip lacks are dropped on reading', () => {
    const edges = [{ id: 'e', from: 'a', to: 'z' }]
    const json = JSON.stringify({ version: 1, cards: [note('a', 0, 0)], edges })
    assert.deepEqual(copy.readClip(json).edges, [])
  })
})

describe('fresh ids', () => {
  test('cards, arrows and frames get new ids, arrows follow their cards', () => {
    const clip = copy.remint(copy.clipOf(board, new Set(['a', 'b']), new Set(['f'])), ids())
    assert.deepEqual(
      clip.cards.map((c) => c.id),
      ['n1', 'n2'],
    )
    assert.deepEqual(clip.frames[0].id, 'n3')
    assert.deepEqual(clip.edges, [{ id: 'n4', from: 'n1', to: 'n2' }])
  })

  test('a copied group becomes a new group of its own', () => {
    const g = { group: 'g' }
    const grouped = doc([note('a', 0, 0, 'A', g), note('b', 300, 0, 'B', g)])
    const clip = copy.remint(copy.clipOf(grouped, new Set(['a', 'b'])), ids())
    assert.deepEqual(
      clip.cards.map((c) => c.group),
      ['n3', 'n3'],
    )
  })

  test('a lone card from a group is not grouped', () => {
    const clip = copy.remint(copy.clipOf(board, new Set(['c'])), ids())
    assert.equal('group' in clip.cards[0], false)
  })
})

describe('where copies land', () => {
  const clip = copy.clipOf(board, new Set(['a', 'b']))

  test('a paste centres on the point', () => {
    assert.deepEqual(copy.pasteOffset(clip, { x: 1250, y: 550 }, height), { dx: 1000, dy: 500 })
  })

  test('a duplicate starts right beside the original', () => {
    assert.deepEqual(copy.besideOffset(clip, height), { dx: 540, dy: 0 })
  })

  test('copies move on to the nearest spot clear of other cards', () => {
    const taken = [{ x: 1000, y: 500, w: 200, h: 100 }]
    const placed = copy.placeClip(clip, 1000, 500, taken, height)
    const boxes = placed.cards.map((c) => ({ x: c.x, y: c.y, w: c.w, h: 100 }))
    const near = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    assert.ok(boxes.every((b) => !near(b, taken[0])))
  })

  test('frames move with their cards', () => {
    const framed = copy.clipOf(board, new Set(['a']), new Set(['f']))
    const placed = copy.placeClip(framed, 10, 20, [], height)
    assert.deepEqual([placed.frames[0].x, placed.frames[0].y], [-30, -20])
    assert.deepEqual([placed.cards[0].x, placed.cards[0].y], [10, 20])
  })
})

describe('adding and removing a clip', () => {
  const clip = copy.remint(copy.clipOf(board, new Set(['a', 'b']), new Set(['f'])), ids())

  test('adds every item', () => {
    const next = copy.withClip(board, clip)
    assert.equal(next.cards.length, 5)
    assert.equal(next.edges.length, 3)
    assert.equal(next.frames.length, 2)
  })

  test('copies are fitted on a canvas that fits everything', () => {
    const next = copy.withClip({ ...board, fitAll: true }, clip)
    assert.ok(next.cards.slice(3).every((c) => c.fit === true))
  })

  test('a paste past the card limit is refused whole', () => {
    const full = doc(Array.from({ length: canvas.MAX_CARDS - 1 }, (_, i) => note(`x${i}`, i, 0)))
    assert.equal(copy.withClip(full, clip), null)
  })

  test('a cut removes the cards, their arrows and the frames', () => {
    const taken = copy.clipOf(board, new Set(['a', 'b']), new Set(['f']))
    const next = copy.withoutClip(board, taken)
    assert.deepEqual(
      next.cards.map((c) => c.id),
      ['c'],
    )
    assert.deepEqual(next.edges, [])
    assert.deepEqual(next.frames, [])
  })
})

describe('text from other apps', () => {
  test('becomes a note at the point', () => {
    const made = copy.noteFromText('  Hello  ', { x: 500, y: 300 }, () => 'id')
    const w = canvas.CARD_WIDTH
    assert.deepEqual(made, { id: 'id', x: 500 - w / 2, y: 300, w, text: 'Hello' })
  })

  test('blank text makes nothing', () => {
    assert.equal(copy.noteFromText(' \n\t ', { x: 0, y: 0 }), null)
  })

  test('long text is cut to what a note holds', () => {
    const made = copy.noteFromText('x'.repeat(canvas.MAX_CARD_TEXT + 50), { x: 0, y: 0 })
    assert.equal(made.text.length, canvas.MAX_CARD_TEXT)
  })
})

describe('frames a copy may land in', () => {
  const frames = [
    { id: 'big', x: 0, y: 0, w: 1000, h: 1000, title: 'Big' },
    { id: 'side', x: 2000, y: 0, w: 300, h: 300, title: 'Side' },
  ]

  test('a frame holding the copy does not push it out', () => {
    const outside = copy.framesOutside(frames, { x: 100, y: 100, w: 200, h: 200 })
    assert.deepEqual(
      outside.map((f) => f.id),
      ['side'],
    )
  })

  test('a frame the copy only overlaps still counts as in the way', () => {
    const outside = copy.framesOutside(frames, { x: 900, y: 100, w: 200, h: 200 })
    assert.deepEqual(
      outside.map((f) => f.id),
      ['big', 'side'],
    )
  })

  test('a frame only as big as the copy does not hold it', () => {
    const outside = copy.framesOutside(frames, { x: 2000, y: 0, w: 300, h: 300 })
    assert.deepEqual(
      outside.map((f) => f.id),
      ['big', 'side'],
    )
  })

  test('the bounds of a clip span its cards and frames', () => {
    const clip = copy.clipOf(board, new Set(['a']), new Set(['f']))
    assert.deepEqual(copy.clipBounds(clip, height), { x: -40, y: -40, w: 580, h: 200 })
  })
})

describe('long pasted text', () => {
  test('is never cut through the middle of a character', () => {
    const text = 'x'.repeat(canvas.MAX_CARD_TEXT - 1) + '\u{1F600}'
    const made = copy.noteFromText(text, { x: 0, y: 0 })
    assert.equal(made.text.length, canvas.MAX_CARD_TEXT - 1)
  })
})

describe('images a clip carries', () => {
  const pic = (id, image) => ({
    ...note(id, 0, 0, `${id}.png`),
    kind: 'image',
    h: 100,
    image: { id: image, w: 10, h: 10 },
  })
  const [a, b] = ['a'.repeat(32), 'b'.repeat(32)]

  test('are named once each, in the order of their cards', () => {
    const board = doc([pic('i1', b), note('n', 0, 0), pic('i2', a), pic('i3', b)])
    const clip = copy.clipOf(board, new Set(['i1', 'n', 'i2', 'i3']))
    assert.deepEqual(copy.clipImages(clip), [b, a])
  })

  test('are none for a clip of notes', () => {
    assert.deepEqual(copy.clipImages(copy.clipOf(board, new Set(['a', 'b']))), [])
  })
})

describe('copies an Alt-drag carries off', () => {
  const ofClip = (clip) => ({
    cards: new Set(clip.cards.map((c) => c.id)),
    frames: new Set(clip.frames.map((f) => f.id)),
  })

  test('sit exactly over the originals, with fresh ids and their own arrows', () => {
    const made = copy.copyInPlace(board, new Set(['a', 'b']), new Set(), ids())
    assert.deepEqual(
      made.clip.cards.map((c) => [c.id, c.x, c.y]),
      [
        ['n1', 0, 0],
        ['n2', 300, 0],
      ],
    )
    assert.deepEqual(made.doc.cards.slice(0, 3), board.cards)
    assert.deepEqual(made.doc.edges.at(-1), { id: 'n3', from: 'n1', to: 'n2' })
  })

  test('leave the originals where they were once carried off', () => {
    const made = copy.copyInPlace(board, new Set(['a']), new Set(['f']), ids())
    const { cards, frames } = ofClip(made.clip)
    const moved = canvas.moveFrames(made.doc, frames, cards, 100, 50)
    assert.deepEqual(moved.cards.slice(0, 3), board.cards)
    assert.deepEqual(moved.frames[0], board.frames[0])
    assert.deepEqual([moved.cards[3].x, moved.cards[3].y], [100, 50])
    assert.deepEqual([moved.frames[1].x, moved.frames[1].y], [60, 10])
  })

  test('keep the order of the originals in the canvas, which their heights follow', () => {
    const made = copy.copyInPlace(board, new Set(['b', 'a']), new Set(), ids())
    assert.deepEqual(
      made.clip.cards.map((c) => c.text),
      ['# A', 'B'],
    )
  })

  test('are refused whole past a limit', () => {
    const full = doc(Array.from({ length: canvas.MAX_CARDS }, (_, i) => note(`x${i}`, i, 0)))
    assert.equal(copy.copyInPlace(full, new Set(['x0']), new Set()), null)
  })

  test('need something to copy', () => {
    assert.equal(copy.copyInPlace(board, new Set(), new Set()), null)
  })
})


describe('clips holding tables', () => {
  const table = (id, chars) => ({
    id,
    x: 0,
    y: 0,
    w: 400,
    h: 300,
    text: 'T',
    kind: 'table',
    table: { sheets: [{ name: '', at: [0, 0], rows: [['é'.repeat(chars)]], size: [1, 1] }] },
  })

  test('a paste that would pass the canvas limit is refused', () => {
    const bytes = (doc) => new TextEncoder().encode(canvas.serializeDoc(doc)).length
    const one = bytes({ ...canvas.emptyDoc(), cards: [table('t0000', 1000)] }) - bytes(canvas.emptyDoc())
    const near = Math.floor((8 * 1024 * 1024 - 4 * one) / one)
    const doc = { ...canvas.emptyDoc(), cards: Array.from({ length: near }, (_, i) => table(`t${i}`, 1000)) }
    const clip = (n) => ({ cards: Array.from({ length: n }, (_, i) => table(`n${i}`, 1000)), edges: [], frames: [] })
    assert.ok(copy.withClip(doc, clip(2)), 'room for two more')
    assert.equal(copy.withClip(doc, clip(8)) === null, true, 'not for eight')
  })

  test('a clip longer than any canvas is not read', () => {
    const json = copy.writeClip({ cards: [table('a', 10)], edges: [], frames: [] })
    assert.ok(copy.readClip(json))
    assert.equal(copy.readClip(json + ' '.repeat(8 * 1024 * 1024)), null)
  })
})
