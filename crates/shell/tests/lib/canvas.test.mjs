// The canvas document (`features/canvas/lib/canvas.ts`) and its channel to Rust (`features/canvas/lib/canvasChannel.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import * as canvas from '../../src/features/canvas/lib/canvas.ts'
import { createCanvasChannel, openingCanvas, sealMessage } from '../../src/features/canvas/lib/canvasChannel.ts'
import { followPushed } from '../../src/features/canvas/lib/canvasPushed.ts'

const card = (id, x = 0, y = 0, text = 'note') => ({ id, x, y, w: canvas.CARD_WIDTH, text })

describe('documents', () => {
  test('an empty or unreadable document starts a blank canvas', () => {
    for (const text of ['{}', '', 'not json', '[]', 'null', '{"version":99}']) {
      assert.deepEqual(canvas.parseDoc(text), canvas.emptyDoc(), text)
    }
  })

  test('stored cards are read back, and malformed ones dropped', () => {
    const stored = JSON.stringify({
      version: 1,
      view: { x: 10, y: -20, k: 2 },
      cards: [card('a', 1, 2, '# Hi'), { id: 'b', x: 'nope' }, null, card('', 0, 0), card('c', 5, 6)],
    })
    const doc = canvas.parseDoc(stored)
    assert.deepEqual(doc.view, { x: 10, y: -20, k: 2 })
    assert.deepEqual(
      doc.cards.map((c) => c.id),
      ['a', 'c'],
    )
    assert.equal(canvas.parseDoc(canvas.serializeDoc(doc)).cards[0].text, '# Hi')
  })

  test('a stored view is clamped to the zoom range, and card widths to theirs', () => {
    const doc = canvas.parseDoc(
      JSON.stringify({ version: 1, view: { x: 0, y: 0, k: 50 }, cards: [{ ...card('a'), w: 5 }] }),
    )
    assert.equal(doc.view.k, canvas.MAX_ZOOM)
    assert.equal(doc.cards[0].w, canvas.MIN_CARD_WIDTH)
  })

  test('cards and frames keep a palette colour and lose anything else', () => {
    const doc = canvas.parseDoc(
      JSON.stringify({
        version: 1,
        cards: [
          { ...card('a'), color: 'green' },
          { ...card('b'), color: 'red; background: url(x)' },
          { ...card('c'), color: 'constructor' },
        ],
        frames: [
          { id: 'f', x: 0, y: 0, w: 400, h: 200, title: 'F', color: 'accent' },
          { id: 'g', x: 0, y: 0, w: 400, h: 200, title: 'G', color: 7 },
        ],
      }),
    )
    assert.deepEqual(doc.cards.map((c) => c.color), ['green', undefined, undefined])
    assert.equal('color' in doc.cards[1], false)
    assert.deepEqual(doc.frames.map((f) => f.color), ['accent', undefined])
    assert.ok(canvas.CARD_COLORS.includes('accent') && canvas.CARD_COLORS.length === 7)
  })

  test('cards are added, changed and removed without touching the original', () => {
    const start = canvas.emptyDoc()
    const one = canvas.addCard(start, card('a'))
    const moved = canvas.updateCard(one, 'a', { x: 40, text: 'moved' })
    const gone = canvas.removeCard(moved, 'a')
    assert.equal(start.cards.length, 0)
    assert.deepEqual(one.cards[0], card('a'))
    assert.deepEqual(moved.cards[0], { ...card('a'), x: 40, text: 'moved' })
    assert.equal(gone.cards.length, 0)
    assert.equal(canvas.updateCard(one, 'missing', { x: 1 }), one)
  })

  test('a card made at a point is centred on it', () => {
    const made = canvas.newCard(500, 300, 'id-1')
    assert.deepEqual(made, { id: 'id-1', x: 500 - canvas.CARD_WIDTH / 2, y: 300 - 20, w: canvas.CARD_WIDTH, text: '' })
  })
})

describe('the view', () => {
  test('zooming keeps the point under the pointer still', () => {
    const view = { x: 100, y: 50, k: 1 }
    const zoomed = canvas.zoomAt(view, 300, 250, 2)
    const before = canvas.toCanvas(view, 300, 250)
    const after = canvas.toCanvas(zoomed, 300, 250)
    assert.equal(zoomed.k, 2)
    assert.ok(Math.abs(before.x - after.x) < 1e-9 && Math.abs(before.y - after.y) < 1e-9)
  })

  test('zoom stops at its limits', () => {
    assert.equal(canvas.zoomAt({ x: 0, y: 0, k: 1 }, 0, 0, 1000).k, canvas.MAX_ZOOM)
    assert.equal(canvas.zoomAt({ x: 0, y: 0, k: 1 }, 0, 0, 0.0001).k, canvas.MIN_ZOOM)
  })
})

describe('the channel', () => {
  const setup = () => {
    const posted = []
    const channel = createCanvasChannel((text) => posted.push(JSON.parse(text)))
    return { posted, channel }
  }

  test('requests carry an id, and replies settle the matching request', async () => {
    const { posted, channel } = setup()
    const listing = channel.list()
    const loading = channel.load('b1')
    assert.deepEqual(posted, [
      { id: 1, op: 'list' },
      { id: 2, op: 'load', canvas: 'b1' },
    ])
    channel.reply({ id: 2, ok: true, value: { id: 'b1', name: 'Plans', doc: '{}', updatedAt: 1 } })
    channel.reply({ id: 1, ok: true, value: [] })
    assert.equal((await loading).name, 'Plans')
    assert.deepEqual(await listing, [])
  })

  test('the canvas opened last comes back as its id, or null', async () => {
    const { posted, channel } = setup()
    const asking = channel.opened()
    const none = channel.opened()
    assert.deepEqual(posted, [
      { id: 1, op: 'opened' },
      { id: 2, op: 'opened' },
    ])
    channel.reply({ id: 1, ok: true, value: 'b1' })
    channel.reply({ id: 2, ok: true, value: 7 })
    assert.equal(await asking, 'b1')
    assert.equal(await none, null)
  })

  test('a failed reply rejects with its message', async () => {
    const { channel } = setup()
    const saving = channel.save('b1', '{}')
    channel.reply({ id: 1, ok: false, error: 'that canvas no longer exists' })
    await assert.rejects(saving, /no longer exists/)
  })

  test('replies that match nothing, or are malformed, are ignored', async () => {
    const { channel } = setup()
    const creating = channel.create('Trip')
    for (const junk of [null, 'text', { id: 99, ok: true }, { id: null, ok: false }, { ok: true }]) {
      channel.reply(junk)
    }
    channel.reply({ id: 1, ok: true, value: { id: 'n', name: 'Trip', updatedAt: 1 } })
    assert.equal((await creating).name, 'Trip')
  })

  test('a copy offers its images, and a paste takes them, by id', async () => {
    const { posted, channel } = setup()
    const ids = ['0123456789abcdef0123456789abcdef']
    const offering = channel.offerImages(ids)
    const taking = channel.takeImages(ids)
    assert.deepEqual(posted, [
      { id: 1, op: 'offerImages', ids },
      { id: 2, op: 'takeImages', ids },
    ])
    channel.reply({ id: 1, ok: true })
    channel.reply({ id: 2, ok: false, error: 'That image is no longer on its canvas.' })
    assert.equal(await offering, null)
    await assert.rejects(taking, /no longer on its canvas/)
  })

  test('an image is sent with its op first and comes back as its id', async () => {
    const posted = []
    const channel = createCanvasChannel((text) => posted.push(text))
    const id = '0123456789abcdef0123456789abcdef'
    const putting = channel.putImage('AAAA', 'BBBB')
    assert.match(posted[0], /^\{"id":1,"op":"putImage",/)
    channel.reply({ id: 1, ok: true, value: { id } })
    assert.equal(await putting, id)
    const odd = channel.putImage('AAAA')
    assert.equal(JSON.parse(posted[1]).preview, undefined)
    channel.reply({ id: 2, ok: true, value: { id: '../frame' } })
    await assert.rejects(odd, /could not keep/)
  })

  test('an item handed over is taken only when a listener places or holds it; Rust keeps the rest', () => {
    const { posted, channel } = setup()
    const item = { kind: 'link', url: 'https://a.example/', text: 'A' }
    assert.equal(channel.sent({ canvas: 'b1', item }), false, 'no one listens')
    const heard = []
    const stop = channel.onSent((canvas, got) => {
      heard.push([canvas, got])
      return canvas === 'b1'
    })
    assert.equal(channel.sent({ canvas: 'b1', item }), true)
    assert.equal(channel.sent({ canvas: 'b2', item }), false, 'a canvas this tab does not show')
    assert.equal(channel.sent({ canvas: 'b1', item: { kind: 'link', url: 'javascript:x', text: 'A' } }), false)
    assert.equal(channel.sent({ canvas: 7, item }), false)
    stop()
    assert.deepEqual(heard, [['b1', item], ['b2', item]])
    assert.equal(posted.length, 0, 'the page keeps nothing itself')
  })

  test('the canvas a load waits on is known until another is asked for or it fails', async () => {
    const { channel } = setup()
    const failed = []
    channel.onLoadFailed((canvas) => failed.push(canvas))
    assert.equal(channel.loading(), null)
    void channel.load('b1').catch(() => undefined)
    assert.equal(channel.loading(), 'b1')
    const second = channel.load('b2')
    assert.equal(channel.loading(), 'b2')
    channel.reply({ id: 2, ok: false, error: 'gone' })
    await assert.rejects(second, /gone/)
    assert.equal(channel.loading(), null)
    assert.deepEqual(failed, ['b2'])
  })

  test('card health reports say whether to start safe, and anything odd reads as not', async () => {
    const { posted, channel } = setup()
    const first = channel.pulse('b1', 'start')
    const second = channel.pulse('b1', 'start')
    const third = channel.pulse('b1', 'beat')
    assert.deepEqual(posted[0], { id: 1, op: 'pulse', canvas: 'b1', state: 'start' })
    channel.reply({ id: 1, ok: true, value: { safe: true } })
    channel.reply({ id: 2, ok: true, value: null })
    channel.reply({ id: 3, ok: true, value: { safe: 'yes' } })
    assert.deepEqual([await first, await second, await third], [true, false, false])
  })

  test('an AI chat streams pushed events to its own listener until the reply', async () => {
    const { posted, channel } = setup()
    const seen = []
    const chatting = channel.aiChat({ request_id: 'r1', messages: [{ role: 'user', content: 'hi' }] }, (e) => seen.push(e))
    assert.deepEqual(posted[0], {
      id: 1,
      op: 'aiChat',
      request_id: 'r1',
      messages: [{ role: 'user', content: 'hi' }],
    })
    channel.ai('r1', { type: 'delta', text: 'He' })
    channel.ai('other', { type: 'delta', text: 'no' })
    for (const junk of [null, 'text', { text: 'x' }, { type: 5 }]) channel.ai('r1', junk)
    channel.ai('r1', { type: 'done' })
    channel.reply({ id: 1, ok: true, value: null })
    await chatting
    channel.ai('r1', { type: 'delta', text: 'late' })
    assert.deepEqual(seen, [{ type: 'delta', text: 'He' }, { type: 'done' }])
  })

  test('AI status, cancel, models and the ground are plain requests', async () => {
    const { posted, channel } = setup()
    const status = channel.aiStatus()
    void channel.aiCancel('r1')
    void channel.ground()
    void channel.aiModels()
    void channel.aiSetModel('qwen3:8b')
    void channel.aiSetModel(null)
    void channel.aiWebSearch('kyoto weather')
    void channel.aiWebFetch('https://example.com/')
    void channel.aiReadDocument('pdf', 'JVBERi0=', 1200)
    void channel.aiMicStart()
    void channel.aiMicStop()
    assert.deepEqual(posted, [
      { id: 1, op: 'aiStatus' },
      { id: 2, op: 'aiCancel', request_id: 'r1' },
      { id: 3, op: 'ground' },
      { id: 4, op: 'aiModels' },
      { id: 5, op: 'aiSetModel', model: 'qwen3:8b' },
      { id: 6, op: 'aiSetModel', model: null },
      { id: 7, op: 'aiWebSearch', query: 'kyoto weather' },
      { id: 8, op: 'aiWebFetch', url: 'https://example.com/' },
      { id: 9, op: 'aiReadDocument', kind: 'pdf', max_chars: 1200, data: 'JVBERi0=' },
      { id: 10, op: 'aiMicStart' },
      { id: 11, op: 'aiMicStop' },
    ])
    channel.reply({ id: 1, ok: true, value: { available: true, model: 'm' } })
    assert.deepEqual(await status, { available: true, model: 'm' })
  })

  test('without the native channel every request fails at once', async () => {
    const channel = createCanvasChannel(null)
    await assert.rejects(channel.list(), /not available/)
  })
})

describe('sealing messages', () => {
  test('a tab token opens each message; without one the text goes as it is', () => {
    assert.equal(sealMessage('abc', '{"id":1}'), 'abc\n{"id":1}')
    assert.equal(sealMessage(null, '{"id":1}'), '{"id":1}')
  })
})

describe('dictation events', () => {
  test('reach every listener until it leaves, and malformed ones are dropped', () => {
    const channel = createCanvasChannel(() => undefined)
    const heard = []
    const leave = channel.onMic((event) => heard.push(event))
    channel.mic({ type: 'heard', text: 'hello', done: false })
    channel.mic({ type: 'bogus' })
    channel.mic({ type: 'ended' })
    leave()
    channel.mic({ type: 'heard', text: 'after', done: true })
    assert.deepEqual(heard, [{ type: 'heard', text: 'hello', done: false }, { type: 'ended' }])
  })
})

describe('values Rust pushes in', () => {
  const isColor = (v) => /^#[0-9a-f]{6}$/i.test(v)

  test('a value already set is applied, and later ones as they arrive', () => {
    const host = { __wisSwipeAccent: '#112233' }
    const applied = []
    followPushed(host, '__wisSwipeAccent', (c) => applied.push(c), isColor)
    host.__wisSwipeAccent = '#445566'
    assert.deepEqual(applied, ['#112233', '#445566'])
    assert.equal(host.__wisSwipeAccent, '#445566', 'other readers still see it')
  })

  test('values that fail the check are ignored', () => {
    const host = {}
    const applied = []
    followPushed(host, '__wisCanvasTheme', (t) => applied.push(t), (v) => v === 'dark' || v === 'light')
    host.__wisCanvasTheme = 'sepia'
    host.__wisCanvasTheme = 42
    host.__wisCanvasTheme = 'light'
    assert.deepEqual(applied, ['light'])
    assert.equal(host.__wisCanvasTheme, 'light')
  })
})

describe('finding canvases', () => {
  const list = [
    { id: 'a', name: 'Trip plans', updatedAt: 1 },
    { id: 'b', name: 'Rust notes', updatedAt: 3 },
    { id: 'c', name: 'Reading list', updatedAt: 2 },
  ]

  test('with no query, the most recently changed come first', () => {
    assert.deepEqual(canvas.matchCanvases(list, '  ').map((c) => c.id), ['b', 'c', 'a'])
  })

  test('a tab opens the canvas it names, else the one opened last, else the most recently changed', () => {
    const listed = canvas.matchCanvases(list, '')
    assert.equal(openingCanvas(listed, 'a', 'c')?.id, 'a')
    assert.equal(openingCanvas(listed, null, 'c')?.id, 'c')
    assert.equal(openingCanvas(listed, 'gone', 'c')?.id, 'c')
    assert.equal(openingCanvas(listed, null, 'gone')?.id, 'b')
    assert.equal(openingCanvas(listed, null, null)?.id, 'b')
    assert.equal(openingCanvas([], null, 'c'), undefined)
  })

  test('a query keeps fuzzy matches, best first', () => {
    assert.deepEqual(canvas.matchCanvases(list, 'notes').map((c) => c.id), ['b'])
    assert.deepEqual(canvas.matchCanvases(list, 'r').map((c) => c.id), ['b', 'c', 'a'])
    assert.deepEqual(canvas.matchCanvases(list, 'trip').map((c) => c.id), ['a'])
    assert.deepEqual(canvas.matchCanvases(list, 'zzz'), [])
  })
})

describe('canvas names', () => {
  test('names are tidied as Rust stores them', () => {
    assert.equal(canvas.tidyName('  Trip \n plans  '), 'Trip plans')
    assert.equal(canvas.tidyName('\t '), '')
    assert.equal(Array.from(canvas.tidyName('😀'.repeat(200))).length, 120, 'capped by character')
  })
})

describe('editing several cards', () => {
  const doc = {
    version: 1,
    view: { x: 0, y: 0, k: 1 },
    cards: [card('a', 0, 0), card('b', 10, 10), card('c', 20, 20)],
    edges: [
      { id: 'ab', from: 'a', to: 'b' },
      { id: 'bc', from: 'b', to: 'c' },
    ],
  }

  test('moving shifts only the chosen cards', () => {
    const moved = canvas.moveCards(doc, new Set(['a', 'c']), 5, -5)
    assert.deepEqual(
      moved.cards.map((c) => [c.id, c.x, c.y]),
      [['a', 5, -5], ['b', 10, 10], ['c', 25, 15]],
    )
    assert.equal(doc.cards[0].x, 0)
  })

  test('removing drops only the chosen cards, and the arrows touching them', () => {
    const left = canvas.removeCards(doc, new Set(['a']))
    assert.deepEqual(left.cards.map((c) => c.id), ['b', 'c'])
    assert.deepEqual(left.edges.map((e) => e.id), ['bc'])
  })
})

describe('box selection', () => {
  test('a box is the same whichever way it was dragged', () => {
    assert.deepEqual(canvas.boxBetween(10, 20, 4, 2), { x: 4, y: 2, w: 6, h: 18 })
  })

  test('cards touching the box are picked', () => {
    const boxes = [
      { id: 'in', x: 10, y: 10, w: 20, h: 20 },
      { id: 'edge', x: 45, y: 10, w: 20, h: 20 },
      { id: 'out', x: 100, y: 100, w: 20, h: 20 },
    ]
    assert.deepEqual(canvas.cardsTouching(boxes, { x: 0, y: 0, w: 50, h: 50 }), ['in', 'edge'])
    assert.deepEqual(canvas.cardsTouching(boxes, { x: 200, y: 200, w: 5, h: 5 }), [])
  })
})

describe('undo history', () => {
  const at = (x, k = 1) => ({ version: 1, view: { x: 0, y: 0, k }, cards: [card('a', x, 0)], edges: [] })

  test('undo and redo step through recorded documents, keeping the current view', () => {
    let history = canvas.record(canvas.emptyHistory(), at(0))
    history = canvas.record(history, at(1))
    const current = at(2, 3)

    const back = canvas.undo(history, current)
    assert.equal(back.doc.cards[0].x, 1)
    assert.equal(back.doc.view.k, 3, 'the view stays where it is')

    const again = canvas.undo(back.history, back.doc)
    assert.equal(again.doc.cards[0].x, 0)
    assert.equal(canvas.undo(again.history, again.doc), null)

    const forward = canvas.redo(again.history, again.doc)
    assert.equal(forward.doc.cards[0].x, 1)
  })

  test('a new change clears redo, and history keeps a bounded past', () => {
    let history = canvas.record(canvas.emptyHistory(), at(0))
    const back = canvas.undo(history, at(1))
    history = canvas.record(back.history, back.doc)
    assert.equal(canvas.redo(history, at(5)), null)

    let long = canvas.emptyHistory()
    for (let i = 0; i < 500; i += 1) long = canvas.record(long, at(i))
    assert.equal(long.past.length, canvas.HISTORY_LIMIT)
    assert.equal(long.past[long.past.length - 1].cards[0].x, 499)
  })
})

describe('arrows', () => {
  const doc = {
    version: 1,
    view: { x: 0, y: 0, k: 1 },
    cards: [card('a'), card('b', 400, 0)],
    edges: [],
  }

  test('stored arrows read back, and ones that cannot stand are dropped', () => {
    const stored = JSON.stringify({
      ...doc,
      edges: [
        { id: 'e1', from: 'a', to: 'b' },
        { id: 'e2', from: 'a', to: 'gone' },
        { id: 'e3', from: 'a', to: 'a' },
        { id: 'e4', from: 'a', to: 'b' },
        { id: 'e5', from: 1, to: 'b' },
        null,
      ],
    })
    assert.deepEqual(canvas.parseDoc(stored).edges, [{ id: 'e1', from: 'a', to: 'b' }])
    assert.deepEqual(canvas.parseDoc(JSON.stringify({ version: 1, cards: [] })).edges, [])
  })

  test('an arrow keeps its line, heads and a tidy label, and loses anything else', () => {
    const stored = JSON.stringify({
      ...doc,
      edges: [
        { id: 'e1', from: 'a', to: 'b', shape: 'straight', heads: 'both', label: '  leads   to ' },
        { id: 'e2', from: 'b', to: 'a', shape: 'dotted', heads: 'sideways', label: 7 },
        { id: 'e3', from: 'a', to: 'c', heads: 'none', label: 'x'.repeat(200) },
      ],
      cards: [...doc.cards, card('c', 800, 0)],
    })
    const [one, two, three] = canvas.parseDoc(stored).edges
    assert.deepEqual(one, { id: 'e1', from: 'a', to: 'b', shape: 'straight', heads: 'both', label: 'leads to' })
    assert.deepEqual(two, { id: 'e2', from: 'b', to: 'a' })
    assert.equal(three.heads, 'none')
    assert.equal(three.label.length, canvas.MAX_LABEL_CHARS)
  })

  test('an arrow joins two different cards once', () => {
    const joined = canvas.addEdge(doc, 'a', 'b', 'e1')
    assert.deepEqual(joined.edges, [{ id: 'e1', from: 'a', to: 'b' }])
    assert.equal(canvas.addEdge(joined, 'a', 'b', 'e2'), joined)
    assert.equal(canvas.addEdge(doc, 'a', 'a', 'e3'), doc)
    assert.equal(canvas.addEdge(doc, 'a', 'missing', 'e4'), doc)
    assert.deepEqual(canvas.removeEdge(joined, 'e1').edges, [])
  })

  test('arrows run between the middles of the facing sides', () => {
    const across = canvas.edgeGeometry({ x: 0, y: 0, w: 100, h: 50 }, { x: 300, y: 0, w: 100, h: 50 })
    assert.deepEqual([across.x1, across.y1, across.x2, across.y2], [100, 25, 300, 25])
    const down = canvas.edgeGeometry({ x: 0, y: 0, w: 100, h: 50 }, { x: 0, y: 300, w: 100, h: 50 })
    assert.deepEqual([down.x1, down.y1, down.x2, down.y2], [50, 50, 50, 300])
    const back = canvas.edgeGeometry({ x: 300, y: 0, w: 100, h: 50 }, { x: 0, y: 0, w: 100, h: 50 })
    assert.deepEqual([back.x1, back.x2], [300, 100])
  })

  const lastTwo = (d) => {
    const nums = d.match(/-?\d+(\.\d+)?/g).map(Number)
    const [cx, cy, x, y] = nums.slice(-4)
    return { cx, cy, x, y }
  }

  test('the curve stops a head-length short, aimed so the tip lands on the side middle', () => {
    const g = canvas.edgeGeometry({ x: 0, y: 0, w: 100, h: 50 }, { x: 300, y: 0, w: 100, h: 50 })
    assert.match(g.d, /^M100,25 C/)
    const end = lastTwo(g.d)
    assert.equal(Math.round(Math.hypot(300 - end.x, 25 - end.y)), canvas.ARROW_LENGTH)
    assert.equal(end.y, 25, 'level cards meet head-on')
  })

  test('the head turns with where the source card sits', () => {
    const below = canvas.edgeGeometry({ x: 0, y: 200, w: 100, h: 50 }, { x: 400, y: 0, w: 100, h: 50 })
    const above = canvas.edgeGeometry({ x: 0, y: -200, w: 100, h: 50 }, { x: 400, y: 0, w: 100, h: 50 })
    const up = lastTwo(below.d)
    const down = lastTwo(above.d)
    assert.ok(up.y > 25, 'coming from below, the head points up and in')
    assert.ok(down.y < 25, 'coming from above, the head points down and in')
    assert.ok(400 - up.x > 0 && 400 - down.x > 0, 'both still enter the left side')
  })

  test('a straight arrow runs side to side, a head short of each end that has one', () => {
    const a = { x: 0, y: 0, w: 100, h: 50 }
    const b = { x: 300, y: 0, w: 100, h: 50 }
    const one = canvas.edgeGeometry(a, b, { shape: 'straight' })
    assert.equal(one.d, `M100,25 L${300 - canvas.ARROW_LENGTH},25`)
    const both = canvas.edgeGeometry(a, b, { shape: 'straight', heads: 'both' })
    assert.equal(both.d, `M${100 + canvas.ARROW_LENGTH},25 L${300 - canvas.ARROW_LENGTH},25`)
    const none = canvas.edgeGeometry(a, b, { shape: 'straight', heads: 'none' })
    assert.equal(none.d, 'M100,25 L300,25')
    assert.deepEqual(one.mid, { x: 200, y: 25 })
  })

  test('a curve without a head reaches the side, and one with two starts a head out', () => {
    const a = { x: 0, y: 0, w: 100, h: 50 }
    const b = { x: 300, y: 0, w: 100, h: 50 }
    const none = lastTwo(canvas.edgeGeometry(a, b, { heads: 'none' }).d)
    assert.deepEqual([none.x, none.y], [300, 25])
    const both = canvas.edgeGeometry(a, b, { heads: 'both' })
    assert.match(both.d, new RegExp(`^M${100 + canvas.ARROW_LENGTH},25 C`))
    const mid = canvas.edgeGeometry(a, b).mid
    assert.equal(mid.y, 25)
    assert.ok(mid.x > 150 && mid.x < 250, `${mid.x} is about halfway`)
  })

  test('a link being drawn leaves its side and stops a head short of the pointer', () => {
    const d = canvas.pointerArrow({ x: 100, y: 25 }, { x: 1, y: 0 }, { x: 400, y: 25 })
    assert.match(d, /^M100,25 C/)
    const end = lastTwo(d)
    assert.equal(Math.round(Math.hypot(400 - end.x, 25 - end.y)), canvas.ARROW_LENGTH)
  })

  test('cards closer than a head get just the head', () => {
    const touching = canvas.edgeGeometry({ x: 0, y: 0, w: 100, h: 50 }, { x: 105, y: 0, w: 100, h: 50 })
    const end = lastTwo(touching.d)
    assert.deepEqual([end.x, end.y], [100, 25])
  })
})

describe('groups', () => {
  const doc = {
    version: 1,
    view: { x: 0, y: 0, k: 1 },
    cards: [card('a'), card('b', 300), card('c', 600)],
    edges: [],
    frames: [],
  }

  test('grouping ties two or more cards, and selecting one picks them all', () => {
    const grouped = canvas.groupCards(doc, new Set(['a', 'b']), 'g1')
    assert.deepEqual(grouped.cards.map((c) => c.group), ['g1', 'g1', undefined])
    assert.deepEqual([...canvas.expandToGroups(grouped, new Set(['a']))].sort(), ['a', 'b'])
    assert.equal(canvas.groupCards(doc, new Set(['a']), 'g2'), doc, 'one card is not a group')
  })

  test('ungrouping frees every card of the touched groups', () => {
    const grouped = canvas.groupCards(doc, new Set(['a', 'b']), 'g1')
    const freed = canvas.ungroupCards(grouped, new Set(['a']))
    assert.deepEqual(freed.cards.map((c) => c.group), [undefined, undefined, undefined])
  })

  test('grouping is offered for loose cards, ungrouping once a group is picked', () => {
    const grouped = canvas.groupCards(doc, new Set(['a', 'b']), 'g1')
    assert.equal(canvas.canGroup(doc, new Set(['a'])), false)
    assert.equal(canvas.canGroup(doc, new Set(['a', 'b'])), true)
    assert.equal(canvas.canGroup(grouped, new Set(['a', 'b'])), false, 'already one group')
    assert.equal(canvas.canGroup(grouped, new Set(['a', 'b', 'c'])), true)
    assert.equal(canvas.canUngroup(doc, new Set(['a', 'b'])), false)
    assert.equal(canvas.canUngroup(grouped, new Set(['b'])), true)
  })

  test('cards picked out of a group can form their own, leaving a lone card free', () => {
    const grouped = canvas.groupCards(doc, new Set(['a', 'b', 'c']), 'g1')
    assert.equal(canvas.canGroup(grouped, new Set(['a', 'b'])), true, 'part of a group')
    const split = canvas.groupCards(grouped, new Set(['a', 'b']), 'g2')
    assert.deepEqual(split.cards.map((c) => c.group), ['g2', 'g2', 'g1'])
    assert.deepEqual([...canvas.expandToGroups(split, new Set(['c']))], ['c'])
    assert.equal(canvas.canUngroup(split, new Set(['c'])), false, 'one card is not a group')
    assert.deepEqual([...canvas.groupsIn(split, new Set(['c']))], [])
  })

  test('the picked groups are listed with their cards', () => {
    const grouped = canvas.groupCards(
      canvas.groupCards(doc, new Set(['a', 'b']), 'g1'),
      new Set(['c']),
      'g2',
    )
    assert.deepEqual([...canvas.groupsIn(grouped, new Set(['a', 'b', 'c']))], [['g1', ['a', 'b']]])
    assert.deepEqual([...canvas.groupsIn(grouped, new Set(['c']))], [])
  })

  test('groups and frames survive a save', () => {
    const grouped = canvas.addFrame(canvas.groupCards(doc, new Set(['a', 'b']), 'g1'), {
      id: 'f1',
      x: -20,
      y: -40,
      w: 700,
      h: 300,
      title: 'Ideas',
    })
    const back = canvas.parseDoc(canvas.serializeDoc(grouped))
    assert.deepEqual(back.cards.map((c) => c.group), ['g1', 'g1', undefined])
    assert.deepEqual(back.frames, grouped.frames)
  })
})

describe('frames', () => {
  const boxes = [
    { id: 'a', x: 0, y: 0, w: 100, h: 50 },
    { id: 'b', x: 200, y: 100, w: 100, h: 50 },
    { id: 'c', x: 900, y: 900, w: 100, h: 50 },
  ]

  test('a frame around cards leaves a margin on every side', () => {
    const box = canvas.frameAround(boxes.slice(0, 2))
    assert.deepEqual(box, {
      x: -canvas.FRAME_PAD,
      y: -canvas.FRAME_PAD,
      w: 300 + 2 * canvas.FRAME_PAD,
      h: 150 + 2 * canvas.FRAME_PAD,
    })
  })

  test('a tighter margin can be asked for', () => {
    assert.deepEqual(canvas.frameAround(boxes.slice(0, 1), 8), { x: -8, y: -8, w: 116, h: 66 })
  })

  test('frames wholly inside another travel with it', () => {
    const frames = [
      { id: 'outer', x: 0, y: 0, w: 1000, h: 1000, title: '' },
      { id: 'inner', x: 100, y: 100, w: 200, h: 200, title: '' },
      { id: 'across', x: 900, y: 900, w: 200, h: 200, title: '' },
    ]
    assert.deepEqual(canvas.framesInside(frames, frames[0]), ['inner'])
  })

  test('a card is in a frame when its centre is', () => {
    const frame = { id: 'f', x: -10, y: -10, w: 260, h: 120, title: '' }
    assert.deepEqual(canvas.cardsInFrame(boxes, frame), ['a'])
  })

  test('moving a frame carries the cards given with it', () => {
    const doc = {
      version: 1,
      view: { x: 0, y: 0, k: 1 },
      cards: [card('a'), card('b', 900)],
      edges: [],
      frames: [{ id: 'f', x: 0, y: 0, w: 400, h: 300, title: 'F' }],
    }
    const moved = canvas.moveFrames(doc, new Set(['f']), new Set(['a']), 10, 20)
    assert.deepEqual([moved.frames[0].x, moved.frames[0].y], [10, 20])
    assert.deepEqual(moved.cards.map((c) => [c.x, c.y]), [[10, 20], [900, 0]])
  })

  test('frames resize within limits, rename, and go without taking their cards', () => {
    const doc = {
      version: 1,
      view: { x: 0, y: 0, k: 1 },
      cards: [card('a')],
      edges: [],
      frames: [{ id: 'f', x: 0, y: 0, w: 400, h: 300, title: 'F' }],
    }
    const small = canvas.resizeFrame(doc, 'f', 5, 5)
    assert.deepEqual([small.frames[0].w, small.frames[0].h], [canvas.MIN_FRAME_W, canvas.MIN_FRAME_H])
    assert.equal(canvas.renameFrame(doc, 'f', '  Plan  ').frames[0].title, 'Plan')
    assert.equal(canvas.renameFrame(doc, 'f', '   ').frames[0].title, 'F', 'a blank title keeps the old one')
    const gone = canvas.removeFrame(doc, 'f')
    assert.deepEqual([gone.frames.length, gone.cards.length], [0, 1])
  })

  test('edits that change nothing hand back the same document', () => {
    const doc = {
      version: 1,
      view: { x: 0, y: 0, k: 1 },
      cards: [card('a')],
      edges: [],
      frames: [{ id: 'f', x: 0, y: 0, w: 400, h: 300, title: 'F' }],
    }
    assert.equal(canvas.removeCards(doc, new Set(['gone'])), doc)
    assert.equal(canvas.removeEdge(doc, 'gone'), doc)
    assert.equal(canvas.removeFrame(doc, 'gone'), doc)
    assert.equal(canvas.moveFrames(doc, new Set(['f']), new Set(['a']), 0, 0), doc)
    assert.equal(canvas.resizeFrame(doc, 'f', 400, 300), doc)
    assert.equal(canvas.resizeFrame(doc, 'gone', 500, 500), doc)
    assert.equal(canvas.renameFrame(doc, 'f', 'F'), doc)
  })

  test('stored frames that cannot stand are dropped', () => {
    const stored = JSON.stringify({
      version: 1,
      cards: [],
      frames: [{ id: 'f', x: 0, y: 0, w: 400, h: 300, title: 'ok' }, { id: 'g', x: 'no' }, null, { id: 'f', x: 0, y: 0, w: 400, h: 300, title: 'dup' }],
    })
    assert.deepEqual(canvas.parseDoc(stored).frames.map((f) => f.title), ['ok'])
  })
})

describe('HTML cards', () => {
  test('a new HTML card is centred on the point with a starter page and a fixed size', () => {
    const made = canvas.newHtmlCard(500, 400, 'h')
    assert.equal(made.kind, 'html')
    assert.deepEqual([made.x + made.w / 2, made.y + made.h / 2], [500, 400])
    assert.match(made.text, /<script>/)
  })

  test('stored HTML cards keep their kind and a sane height, and may hold longer text', () => {
    const long = 'x'.repeat(100_000)
    const stored = JSON.stringify({
      version: 1,
      cards: [
        { id: 'h', x: 0, y: 0, w: 400, h: 99_999, text: long, kind: 'html' },
        { id: 'n', x: 0, y: 0, w: 280, h: 300, text: long, kind: 'chart' },
        { id: 'z', x: 0, y: 0, w: 400, text: '<p>', kind: 'html' },
      ],
    })
    const [html, note, bare] = canvas.parseDoc(stored).cards
    assert.deepEqual([html.kind, html.h, html.text.length], ['html', canvas.MAX_CARD_HEIGHT, 100_000])
    assert.deepEqual([note.kind, note.h, note.text.length], [undefined, undefined, 20_000], 'unknown kinds read as notes')
    assert.equal(bare.h, canvas.HTML_CARD_HEIGHT)
  })

  test('resizing keeps an HTML card within limits and gives a note only a width', () => {
    const doc = {
      version: 1,
      view: { x: 0, y: 0, k: 1 },
      cards: [canvas.newHtmlCard(0, 0, 'h'), card('n')],
      edges: [],
      frames: [],
    }
    const small = canvas.resizeCard(doc, 'h', 1, 1).cards[0]
    assert.deepEqual([small.w, small.h], [canvas.MIN_CARD_WIDTH, canvas.MIN_CARD_HEIGHT])
    const note = canvas.resizeCard(doc, 'n', 500, 500).cards[1]
    assert.deepEqual([note.w, note.h], [500, undefined])
    assert.equal(canvas.resizeCard(doc, 'n', 99_999, 1).cards[1].w, canvas.MAX_CARD_WIDTH)
    const same = doc.cards[0]
    assert.equal(canvas.resizeCard(doc, 'h', same.w, same.h), doc)
    assert.equal(canvas.resizeCard(doc, 'n', canvas.CARD_WIDTH, 1), doc)
  })
})

describe('note shapes', () => {
  const docOf = (...cards) => ({ version: 1, view: { x: 0, y: 0, k: 1 }, cards, edges: [], frames: [] })

  test('a shape is kept on notes only, with a height of its own', () => {
    const doc = canvas.parseDoc(
      JSON.stringify(
        docOf(
          { ...card('a'), shape: 'diamond' },
          { ...card('b'), shape: 'diamond', h: 90 },
          { ...card('c'), shape: 'hexagon' },
          { ...canvas.newHtmlCard(0, 0, 'h'), shape: 'ellipse' },
        ),
      ),
    )
    const [a, b, c, h] = doc.cards
    assert.deepEqual([a.shape, a.h], ['diamond', canvas.SHAPE_SIZE.diamond.h])
    assert.deepEqual([b.shape, b.h], ['diamond', 90])
    assert.deepEqual(['shape' in c, 'h' in c], [false, false])
    assert.equal('shape' in h, false)
  })

  test('shaping a note takes the shape size; reshaping keeps it; plain drops the height', () => {
    const doc = docOf(card('a'), { ...canvas.newHtmlCard(0, 0, 'h') })
    const shaped = canvas.setCardsShape(doc, ['a', 'h'], 'ellipse')
    assert.deepEqual([shaped.cards[0].shape, shaped.cards[0].w, shaped.cards[0].h], ['ellipse', 220, 140])
    assert.equal('shape' in shaped.cards[1], false, 'visuals take no shape')
    const resized = canvas.resizeCard(shaped, 'a', 300, 300)
    const reshaped = canvas.setCardsShape(resized, ['a'], 'diamond')
    assert.deepEqual([reshaped.cards[0].w, reshaped.cards[0].h], [300, 300])
    const plain = canvas.setCardsShape(reshaped, ['a'], 'rect')
    assert.deepEqual(['shape' in plain.cards[0], 'h' in plain.cards[0], plain.cards[0].w], [false, false, 300])
    assert.equal(canvas.setCardsShape(plain, ['a'], 'rect'), plain)
  })

  test('a shaped note resizes both ways, down to the shape minimum', () => {
    const doc = canvas.setCardsShape(docOf(card('a')), ['a'], 'pill')
    const small = canvas.resizeCard(doc, 'a', 1, 1).cards[0]
    assert.deepEqual([small.w, small.h], [canvas.MIN_CARD_WIDTH, canvas.MIN_SHAPE_HEIGHT])
  })

  test('an arrow meets a parallelogram on its slanted sides', () => {
    const a = { x: 0, y: 0, w: 200, h: 100, slant: 24 }
    const b = { x: 400, y: 0, w: 200, h: 100, slant: 24 }
    const g = canvas.edgeGeometry(a, b)
    assert.deepEqual([g.x1, g.x2], [200 - 12, 400 + 12])
  })
})

describe('collapsing and shrinking cards', () => {
  const docOf = (...cards) => ({ version: 1, view: { x: 0, y: 0, k: 1 }, cards, edges: [], frames: [] })
  const shaped = { ...card('s'), shape: 'diamond', w: 200, h: 180 }
  const visual = { ...canvas.newHtmlCard(0, 0, 'h'), w: 500, h: 300 }

  test('collapsing shrinks cards to a square and remembers their size', () => {
    const doc = docOf(card('n'), shaped, visual)
    const folded = canvas.setCardsCollapsed(doc, ['n', 's', 'h'], true)
    for (const c of folded.cards) assert.deepEqual([c.w, c.h], [canvas.COLLAPSED_SIZE, canvas.COLLAPSED_SIZE])
    assert.deepEqual(
      folded.cards.map((c) => c.collapsed),
      [{ w: canvas.CARD_WIDTH }, { w: 200, h: 180 }, { w: 500, h: 300 }],
    )
    assert.equal(canvas.setCardsCollapsed(folded, ['n'], true), folded)
  })

  test('restoring gives back the exact size, and a plain note its own height again', () => {
    const doc = docOf(card('n'), shaped, visual)
    const back = canvas.setCardsCollapsed(canvas.setCardsCollapsed(doc, ['n', 's', 'h'], true), ['n', 's', 'h'], false)
    assert.deepEqual(back.cards, doc.cards)
  })

  test('a collapsed card reads back as collapsed, and a broken record as open', () => {
    const doc = canvas.parseDoc(
      JSON.stringify(
        docOf(
          { ...card('a'), w: 280, collapsed: { w: 280 } },
          { ...visual, collapsed: { w: 99_999, h: 300 } },
          { ...card('c'), collapsed: { w: 'wide' } },
        ),
      ),
    )
    const [a, h, c] = doc.cards
    assert.deepEqual([a.w, a.h, a.collapsed], [canvas.COLLAPSED_SIZE, canvas.COLLAPSED_SIZE, { w: 280 }])
    assert.deepEqual(h.collapsed, { w: canvas.MAX_CARD_WIDTH, h: 300 })
    assert.deepEqual(['collapsed' in c, 'h' in c], [false, false])
  })

  test('a collapsed card neither grows to fit nor takes a hand resize', () => {
    const doc = canvas.setCardsCollapsed(docOf({ ...visual, fit: true }), ['h'], true)
    assert.equal(canvas.growCard(doc, 'h', 900, 900), doc)
    assert.equal(canvas.resizeCard(doc, 'h', 400, 400), doc)
    assert.equal(canvas.setCardsShape(canvas.setCardsCollapsed(docOf(card('n')), ['n'], true), ['n'], 'pill').cards[0].shape, undefined)
  })

  test('shrinking makes sized cards small squares and plain notes their narrowest', () => {
    const doc = docOf({ ...card('n'), fit: true }, shaped, visual)
    const small = canvas.shrinkCards(doc, ['n', 's', 'h'])
    assert.deepEqual(
      small.cards.map((c) => [c.w, c.h, 'fit' in c]),
      [
        [canvas.MIN_CARD_WIDTH, undefined, false],
        [canvas.SMALL_SQUARE, canvas.SMALL_SQUARE, false],
        [canvas.SMALL_SQUARE, canvas.SMALL_SQUARE, false],
      ],
    )
    assert.equal(canvas.shrinkCards(small, ['n', 's', 'h']), small)
    const folded = canvas.setCardsCollapsed(doc, ['h'], true)
    assert.equal(canvas.shrinkCards(folded, ['h']), folded, 'collapsed cards keep their size')
  })
})

describe('cards that fit their content', () => {
  const fitted = (id, extra = {}) => ({ ...card(id), fit: true, ...extra })
  const docOf = (...cards) => ({ version: 1, view: { x: 0, y: 0, k: 1 }, cards, edges: [], frames: [] })

  test('the switch is kept only when on', () => {
    const doc = canvas.parseDoc(
      JSON.stringify(docOf(fitted('a'), { ...card('b'), fit: false }, { ...card('c'), fit: 'yes' })),
    )
    assert.deepEqual(
      doc.cards.map((c) => c.fit),
      [true, undefined, undefined],
    )
  })

  test('switching it sets every picked card, and a no-op keeps the document', () => {
    const doc = docOf(card('a'), fitted('b'), card('c'))
    const on = canvas.setCardsFit(doc, ['a', 'b'], true)
    assert.deepEqual(
      on.cards.map((c) => c.fit),
      [true, true, undefined],
    )
    const off = canvas.setCardsFit(on, ['a', 'b'], false)
    assert.deepEqual(
      off.cards.map((c) => 'fit' in c),
      [false, false, false],
    )
    assert.equal(canvas.setCardsFit(doc, ['b'], true), doc)
    assert.equal(canvas.setCardsFit(doc, ['a'], false), doc)
  })

  test('resizing by hand turns it off', () => {
    const doc = docOf(fitted('n'), { ...canvas.newHtmlCard(0, 0, 'h'), fit: true })
    assert.equal('fit' in canvas.resizeCard(doc, 'n', 400, 0).cards[0], false)
    assert.equal('fit' in canvas.resizeCard(doc, 'h', 600, 400).cards[1], false)
  })

  test('fit all is kept only when on', () => {
    const on = canvas.parseDoc(JSON.stringify({ ...docOf(card('a')), fitAll: true }))
    const odd = canvas.parseDoc(JSON.stringify({ ...docOf(card('a')), fitAll: 1 }))
    assert.deepEqual([on.fitAll, 'fitAll' in odd], [true, false])
  })

  test('fit all switches every card at once, and a no-op keeps the document', () => {
    const doc = docOf(card('a'), fitted('b'))
    const on = canvas.setFitAll(doc, true)
    assert.equal(on.fitAll, true)
    assert.deepEqual(
      on.cards.map((c) => c.fit),
      [true, true],
    )
    assert.equal(canvas.setFitAll(on, true), on)
    const off = canvas.setFitAll(on, false)
    assert.equal('fitAll' in off, false)
    assert.deepEqual(
      off.cards.map((c) => 'fit' in c),
      [false, false],
    )
    const plain = docOf(card('a'))
    assert.equal(canvas.setFitAll(plain, false), plain)
  })

  test('cards added while fit all is on start fitted', () => {
    const on = canvas.setFitAll(docOf(), true)
    assert.equal(canvas.addCard(on, card('new')).cards[0].fit, true)
    assert.equal('fit' in canvas.addCard(docOf(), card('new')).cards[0], false)
  })

  test('growing only widens or heightens a card that fits, within limits', () => {
    const html = { ...canvas.newHtmlCard(0, 0, 'h'), fit: true }
    const doc = docOf(fitted('n'), html, card('plain'))
    const wide = canvas.growCard(doc, 'n', 700)
    assert.deepEqual([wide.cards[0].w, wide.cards[0].h], [700, undefined])
    assert.equal(canvas.growCard(doc, 'n', 100), doc, 'never narrower')
    const big = canvas.growCard(doc, 'h', 99_999, 99_999).cards[1]
    assert.deepEqual([big.w, big.h], [canvas.MAX_CARD_WIDTH, canvas.MAX_CARD_HEIGHT])
    const taller = canvas.growCard(doc, 'h', 10, html.h + 50).cards[1]
    assert.deepEqual([taller.w, taller.h], [html.w, html.h + 50])
    assert.equal(canvas.growCard(doc, 'plain', 900), doc, 'only cards set to fit')
    assert.equal(canvas.growCard(doc, 'gone', 900), doc)
  })
})

describe('paused HTML cards', () => {
  test('show their page title, tidied, or a plain name', () => {
    assert.equal(canvas.htmlTitle('<title>  Sales &amp; costs\n 2026 </title><p>x'), 'Sales & costs 2026')
    assert.equal(canvas.htmlTitle('<TITLE id=t>&lt;Q3&gt;</TITLE>'), '<Q3>')
    assert.equal(canvas.htmlTitle('<p>no title</p>'), 'HTML card')
    assert.equal(canvas.htmlTitle('<title> </title>'), 'HTML card')
    assert.equal(canvas.htmlTitle(`<title>${'x'.repeat(200)}</title>`).length, 80)
  })
})

describe('captioned image cards', () => {
  const ID = '0123456789abcdef0123456789abcdef'
  const stored = (card) =>
    JSON.stringify({ version: 1, view: { x: 0, y: 0, k: 1 }, cards: [card], edges: [], frames: [] })

  test('an image card keeps its caption, and its height makes room for it', () => {
    const image = { id: 'p', x: 0, y: 0, w: 400, kind: 'image', image: { id: ID, w: 800, h: 400 }, text: 'Deck · Page 2', caption: true }
    const read = canvas.parseDoc(stored(image)).cards[0]
    assert.equal(read.caption, true)
    assert.equal(read.h, 200 + 28)
  })

  test('an image card keeps the text of the page it came from, and other cards have none', () => {
    const lines = [[0.1, 0.1, 0.5, 0.05, 'Fair trade'], [0.1, 0.2, 2, 0.05, 'Routes'], ['x'], [0, 0, 0, 0, '']]
    const image = { id: 'p', x: 0, y: 0, w: 400, kind: 'image', image: { id: ID, w: 800, h: 400 }, text: 'x', lines }
    assert.deepEqual(canvas.parseDoc(stored(image)).cards[0].lines, [
      [0.1, 0.1, 0.5, 0.05, 'Fair trade'],
      [0.1, 0.2, 1, 0.05, 'Routes'],
    ])
    assert.equal('lines' in canvas.parseDoc(stored({ ...image, lines: [['x']] })).cards[0], false)
    const many = Array.from({ length: 120 }, (_, i) => [0, 0, 0.1, 0.1, `line ${i}`])
    assert.equal(canvas.parseDoc(stored({ ...image, lines: many })).cards[0].lines.length, 100)
    const note = { id: 'n', x: 0, y: 0, w: 200, text: 'Hi', lines }
    assert.equal('lines' in canvas.parseDoc(stored(note)).cards[0], false)
  })

  test('other cards have no caption', () => {
    const note = { id: 'n', x: 0, y: 0, w: 200, text: 'Hi', caption: true }
    assert.equal(canvas.parseDoc(stored(note)).cards[0].caption, undefined)
    const image = { id: 'p', x: 0, y: 0, w: 400, kind: 'image', image: { id: ID, w: 800, h: 400 }, text: 'x', caption: 'yes' }
    assert.equal(canvas.parseDoc(stored(image)).cards[0].caption, undefined)
  })
})
