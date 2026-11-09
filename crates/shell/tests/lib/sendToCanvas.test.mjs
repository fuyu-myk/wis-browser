// "Send to canvas" in the page menu: what a right-click sends and the rows
// that send it (`features/page-tools/sendToCanvas.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import * as send from '../../src/features/page-tools/sendToCanvas.ts'

const page = { url: 'https://a.example/post', title: 'A post' }
const at = (over = {}) => ({ selection: null, imageSrc: null, linkHref: null, linkText: null, ...over })

describe('what a right-click sends', () => {
  test('the selection first, then the link, then the page', () => {
    assert.deepEqual(send.sentItemFor(at({ selection: 'Said', linkHref: 'https://b.example/' }), page), {
      kind: 'quote',
      text: 'Said',
      url: page.url,
      title: page.title,
    })
    assert.deepEqual(send.sentItemFor(at({ linkHref: 'https://b.example/', linkText: 'B' }), page), {
      kind: 'link',
      url: 'https://b.example/',
      text: 'B',
    })
    assert.deepEqual(send.sentItemFor(at({ selection: '   ' }), page), { kind: 'page', ...page })
  })

  test('an image comes after the selection and before its link, named by its file', () => {
    const image = 'https://cdn.example/img/My%20photo.jpg?w=2'
    assert.deepEqual(send.sentItemFor(at({ imageSrc: image, linkHref: 'https://b.example/' }), page), {
      kind: 'image',
      src: image,
      name: 'My photo.jpg',
    })
    assert.equal(send.sentItemFor(at({ selection: 'Said', imageSrc: image }), page).kind, 'quote')
    assert.equal(send.sentItemFor(at({ imageSrc: 'https://cdn.example/' }), page).name, '')
    assert.equal(send.sentItemFor(at({ imageSrc: 'https://cdn.example/a%E0%A4%A.png' }), page).name, 'a%E0%A4%A.png')
    assert.deepEqual(send.sentItemFor(at({ imageSrc: 'data:image/png;base64,AAAA' }), page), { kind: 'page', ...page })
  })

  test('only web pages and links are sent', () => {
    assert.equal(send.sentItemFor(at(), { url: 'wis-canvas://localhost/?canvas=x', title: 'Plans' }), null)
    assert.equal(send.sentItemFor(at({ selection: 'Said' }), { url: 'about:newtab', title: '' }), null)
    assert.deepEqual(send.sentItemFor(at({ linkHref: 'https://b.example/' }), { url: 'about:newtab', title: '' }), {
      kind: 'link',
      url: 'https://b.example/',
      text: '',
    })
    assert.equal(send.sentItemFor(at({ linkHref: 'javascript:x' }), null), null)
  })
})

describe('the rows that send it', () => {
  const link = { kind: 'link', url: 'https://b.example/', text: 'B' }
  const canvas = (id, name) => ({ id, name, updatedAt: 0 })

  test('the canvas opened last leads, the others and a new one follow', () => {
    const rows = send.sendRows(link, [canvas('a', 'Plans'), canvas('b', 'Ideas'), canvas('c', 'Trip')])
    assert.deepEqual(
      rows.map((r) => [r.label, r.section ?? null, r.canvas, r.fresh]),
      [
        ['Send link to “Plans”', null, 'a', false],
        ['Ideas', 'Send to another canvas', 'b', false],
        ['Trip', null, 'c', false],
        ['New canvas', null, null, true],
      ],
    )
  })

  test('the others are few, and a lone canvas still offers a new one', () => {
    const many = Array.from({ length: 9 }, (_, i) => canvas(`c${i}`, `C${i}`))
    assert.equal(send.sendRows(link, many).length, 1 + send.MAX_OTHER_CANVASES + 1)
    assert.deepEqual(
      send.sendRows({ kind: 'page', url: 'https://a.example/', title: 'A' }, [canvas('a', 'Plans')]).map((r) => [r.label, r.section ?? null]),
      [
        ['Send page to “Plans”', null],
        ['New canvas', 'Send to another canvas'],
      ],
    )
  })

  test('with no canvas yet, one is made; with the list unknown, Rust picks', () => {
    const quote = { kind: 'quote', text: 'Said', url: 'https://a.example/', title: 'A' }
    assert.deepEqual(
      send.sendRows(quote, []).map((r) => [r.label, r.canvas, r.fresh]),
      [['Send selection to a new canvas', null, true]],
    )
    assert.deepEqual(
      send.sendRows(quote, null).map((r) => [r.label, r.canvas, r.fresh]),
      [['Send selection to canvas', null, false]],
    )
  })

  test('rows under the heading still say what they send', () => {
    const rows = send.sendRows(link, [canvas('a', 'Plans'), canvas('b', 'Ideas')])
    assert.deepEqual(
      rows.map((r) => r.spoken ?? r.label),
      ['Send link to “Plans”', 'Send link to “Ideas”', 'Send link to a new canvas'],
    )
  })

  test('an image row says it sends an image', () => {
    const image = { kind: 'image', src: 'https://cdn.example/a.png', name: 'a.png' }
    assert.equal(send.sendRows(image, [canvas('a', 'Plans')])[0].label, 'Send image to “Plans”')
  })

  test('the toast names the canvas', () => {
    assert.equal(send.sentToast('Plans'), 'Sent to “Plans”')
  })
})
