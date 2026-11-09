// Items sent to a canvas from a page: checking them, their Markdown, and the
// cards they become (`features/canvas/lib/canvasSent.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import * as canvas from '../../src/features/canvas/lib/canvas.ts'
import * as sent from '../../src/features/canvas/lib/canvasSent.ts'

const ids = () => {
  let n = 0
  return () => `s${++n}`
}

describe('reading a sent item', () => {
  test('links, pages and quotes come through with web addresses only', () => {
    assert.deepEqual(sent.readSent({ kind: 'link', url: 'https://a.example/x', text: 'A' }), {
      kind: 'link',
      url: 'https://a.example/x',
      text: 'A',
    })
    assert.deepEqual(sent.readSent({ kind: 'page', url: 'http://a.example/', title: 'Home' }), {
      kind: 'page',
      url: 'http://a.example/',
      title: 'Home',
    })
    assert.deepEqual(sent.readSent({ kind: 'quote', text: 'Said', url: 'https://a.example/', title: 'T' }), {
      kind: 'quote',
      text: 'Said',
      url: 'https://a.example/',
      title: 'T',
    })
    for (const bad of [
      { kind: 'link', url: 'javascript:alert(1)', text: 'x' },
      { kind: 'link', url: 'not a url', text: 'x' },
      { kind: 'page', url: 'https://a.example/', title: 3 },
      { kind: 'note', url: 'https://a.example/', text: 'x' },
      { kind: 'quote', url: 'https://a.example/', title: 'T', text: '' },
      null,
      'link',
    ]) {
      assert.equal(sent.readSent(bad), null, JSON.stringify(bad))
    }
  })

  test('long text is cut to what a card holds', () => {
    const item = sent.readSent({ kind: 'quote', text: 'x'.repeat(50_000), url: 'https://a.example/', title: 'T' })
    assert.ok(sent.sentText(item).length <= canvas.MAX_CARD_TEXT)
    const titled = sent.readSent({ kind: 'quote', text: 'Said', url: 'https://a.example/', title: 't'.repeat(30_000) })
    assert.ok(sent.sentText(titled).length <= canvas.MAX_CARD_TEXT + 64)
    assert.ok(sent.sentText(titled).startsWith('> Said'))
  })

  test('addresses come back normalised, and overlong ones are refused', () => {
    assert.equal(sent.readSent({ kind: 'page', url: 'https://a.example/a\tb c', title: 'A' }).url, 'https://a.example/ab%20c')
    assert.equal(sent.readSent({ kind: 'page', url: `https://a.example/${'x'.repeat(5000)}`, title: 'A' }), null)
  })

  test('an item goes on the canvas shown, waits for the one loading, else is kept', () => {
    assert.equal(sent.routeSent('a', 'a', 'a'), 'place')
    assert.equal(sent.routeSent('b', 'a', 'b'), 'hold')
    assert.equal(sent.routeSent('c', 'a', 'b'), 'keep')
    assert.equal(sent.routeSent('c', null, null), 'keep')
  })

  test('an image names a stored image by id and size, called by its file', () => {
    const id = '0123456789abcdef0123456789abcdef'
    assert.deepEqual(sent.readSent({ kind: 'image', id, w: 640, h: 480, name: 'My photo.jpg' }), {
      kind: 'image',
      id,
      w: 640,
      h: 480,
      name: 'My photo',
    })
    assert.equal(sent.readSent({ kind: 'image', id, w: 1, h: 1, name: '' }).name, 'Image')
    for (const bad of [
      { kind: 'image', id: '../x', w: 1, h: 1, name: 'a' },
      { kind: 'image', id, w: 0, h: 1, name: 'a' },
      { kind: 'image', id, w: 1, h: 'tall', name: 'a' },
      { kind: 'image', id, w: 1, h: 1 },
    ]) {
      assert.equal(sent.readSent(bad), null, JSON.stringify(bad))
    }
  })

  test('only an image larger than its preview is stored again', () => {
    const id = '0123456789abcdef0123456789abcdef'
    assert.equal(sent.needsStoring({ kind: 'image', id, w: 2000, h: 900, name: 'a' }), true)
    assert.equal(sent.needsStoring({ kind: 'image', id, w: 1024, h: 1024, name: 'a' }), false)
    assert.equal(sent.needsStoring({ kind: 'link', url: 'https://a.example/', text: 'A' }), false)
  })

  test('a document names its waiting items only when it has some', () => {
    const doc = JSON.stringify({
      version: 1,
      cards: [],
      inbox: [{ kind: 'link', url: 'https://a.example/', text: 'A' }, { kind: 'link', url: 'ftp://x' }],
    })
    assert.deepEqual(sent.readInbox(doc), [{ kind: 'link', url: 'https://a.example/', text: 'A' }])
    assert.deepEqual(sent.readInbox('{"version":1,"cards":[]}'), [])
    assert.deepEqual(sent.readInbox('not json "inbox"'), [])
  })
})

describe('the Markdown a sent item becomes', () => {
  test('a link keeps its text, on one line and without brackets that would end it', () => {
    assert.equal(
      sent.sentText({ kind: 'link', url: 'https://a.example/x', text: 'Read [this]\n  now' }),
      '[Read (this) now](https://a.example/x)',
    )
    assert.equal(
      sent.sentText({ kind: 'link', url: 'https://a.example/x', text: '  ' }),
      '[a.example](https://a.example/x)',
    )
  })

  test('brackets in an address cannot end the link early', () => {
    assert.equal(
      sent.sentText({ kind: 'page', url: 'https://en.wiki.example/Foo_(bar)', title: 'Foo' }),
      '[Foo](https://en.wiki.example/Foo_%28bar%29)',
    )
  })

  test('a quote keeps its lines, blank ones too, with its page under it', () => {
    assert.equal(
      sent.sentText({ kind: 'quote', text: '# Not a heading\n\n- not a list', url: 'https://a.example/', title: 'Source' }),
      '> # Not a heading\n>\n> - not a list\n\n[Source](https://a.example/)',
    )
  })
})

describe('the cards sent items become', () => {
  test('they stack in a column centred on the point', () => {
    const cards = sent.sentCards(
      [
        { kind: 'link', url: 'https://a.example/', text: 'A' },
        { kind: 'quote', text: 'Said', url: 'https://a.example/', title: 'T' },
      ],
      { x: 500, y: 300 },
      [],
      ids(),
    )
    assert.deepEqual(
      cards.map((c) => c.id),
      ['s1', 's2'],
    )
    assert.equal(cards[0].x + cards[0].w / 2, 500)
    assert.equal(cards[1].x + cards[1].w / 2, 500)
    assert.ok(cards[1].y > cards[0].y)
    const top = cards[0].y
    const bottom = cards[1].y + 50
    assert.ok(top < 300 && bottom > 300, 'the column sits across the point')
    assert.ok(cards.every((c) => c.kind === undefined && c.text.length > 0))
  })

  test('an image becomes an image card sized like an added one', () => {
    const id = '0123456789abcdef0123456789abcdef'
    const [card] = sent.sentCards([{ kind: 'image', id, w: 1200, h: 600, name: 'Chart' }], { x: 500, y: 300 }, [], ids())
    assert.deepEqual(
      { kind: card.kind, image: card.image, text: card.text, w: card.w, h: card.h },
      { kind: 'image', image: { id, w: 1200, h: 600 }, text: 'Chart', w: 480, h: 240 },
    )
    assert.equal(card.x + card.w / 2, 500)
    assert.equal(card.y + card.h / 2, 300)
  })

  test('a stored-again image replaces the one its cards were placed with', () => {
    const from = { id: '0123456789abcdef0123456789abcdef', w: 4000, h: 2000 }
    const to = { id: 'fedcba9876543210fedcba9876543210', w: 2560, h: 1280 }
    const card = (id, image) => ({ id, x: 0, y: 0, w: 480, h: 240, kind: 'image', image, text: 'A' })
    const doc = {
      ...canvas.emptyDoc(),
      cards: [card('a', from), card('b', from), card('c', { ...from, id: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' })],
    }
    const next = sent.swapImage(doc, ['a', 'c'], from.id, to)
    assert.deepEqual(
      next.cards.map((c) => c.image.id),
      [to.id, from.id, 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'],
    )
    assert.equal(sent.swapImage(doc, ['x'], from.id, to), doc, 'nothing to replace keeps the document')
  })

  test('they move clear of cards already there', () => {
    const taken = [{ x: 300, y: 200, w: 400, h: 200 }]
    const [card] = sent.sentCards([{ kind: 'page', url: 'https://a.example/', title: 'A' }], { x: 500, y: 300 }, taken, ids())
    const box = { x: card.x, y: card.y, w: card.w, h: 44 }
    const overlaps = box.x < 700 && 300 < box.x + box.w && box.y < 400 && 200 < box.y + box.h
    assert.equal(overlaps, false)
  })
})
