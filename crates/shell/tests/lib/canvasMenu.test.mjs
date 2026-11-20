// The canvas's right-click menu: what it offers for the card it opened on
// (`features/canvas/lib/canvasMenu.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { canvasMenuItems, menuCard, menuState } from '../../src/features/canvas/lib/canvasMenu.ts'

const docOf = (...cards) => ({ version: 1, view: { x: 0, y: 0, k: 1 }, cards, edges: [], frames: [] })
const image = { id: 'a'.repeat(32), w: 800, h: 450 }
const deckOf = (kind) => ({ id: 'd', x: 0, y: 0, w: 520, h: 520, kind: 'deck', text: 'Deck', deck: { kind, slides: [{ image }] } })

function itemsFor(card) {
  const ran = []
  const commands = new Proxy({}, { get: (_, name) => (...args) => ran.push([name, ...args]) })
  const can = menuState(docOf(card), new Set([card.id]), false)
  return { items: canvasMenuItems({ x: 0, y: 0 }, can, commands, menuCard(card)), ran }
}

test('a deck offers its page as a card first, a slide for slides', () => {
  const { items, ran } = itemsFor(deckOf('pdf'))
  assert.equal(items[0].label, 'Extract page')
  assert.equal(items[1].label, 'New card')
  assert.equal(items[1].divided, true)
  items[0].run()
  assert.deepEqual(ran, [['extractPage', 'd']])
  assert.equal(itemsFor(deckOf('pptx')).items[0].label, 'Extract slide')
  assert.equal(itemsFor(deckOf(undefined)).items[0].label, 'Extract slide')
})

test('an HTML card offers editing, and a note nothing of its own', () => {
  const html = itemsFor({ id: 'h', x: 0, y: 0, w: 300, h: 200, kind: 'html', text: '<p>Hi</p>' })
  assert.equal(html.items[0].label, 'Edit HTML')
  html.items[0].run()
  assert.deepEqual(html.ran, [['editCard', 'h']])
  const note = itemsFor({ id: 'n', x: 0, y: 0, w: 200, text: 'Hi' })
  assert.equal(note.items[0].label, 'New card')
  assert.ok(!note.items[0].divided)
})
