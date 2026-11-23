// A deck's page made into an image card of its own, captioned with the deck's
// name and the page (`features/canvas/lib/deckPage.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { CAPTION_HEIGHT, MAX_IMAGE_NAME } from '../../src/features/canvas/lib/canvas.ts'
import { cardSize } from '../../src/features/canvas/lib/canvasImages.ts'
import { GAP } from '../../src/features/canvas/lib/canvasLayout.ts'
import { pageCaption, pageCard } from '../../src/features/canvas/lib/deckPage.ts'

const id = (n) => String(n).padStart(32, 'a')
const slide = (n) => ({ image: { id: id(n), w: 2048, h: 1152 } })
const deckCard = (extra = {}) => ({
  id: 'd',
  x: 100,
  y: 50,
  w: 560,
  h: 500,
  kind: 'deck',
  text: 'Lecture 4',
  deck: { slides: [slide(1), slide(2), slide(3)], kind: 'pdf', at: 2 },
  ...extra,
})
const docOf = (...cards) => ({ version: 1, view: { x: 0, y: 0, k: 1 }, cards, edges: [], frames: [] })
const box = (c) => ({ x: c.x, y: c.y, w: c.w, h: c.h ?? 100 })
const made = (doc, place = {}) => pageCard(doc, 'd', place, doc.cards.map(box), () => 'n')
const overlaps = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h

describe('a page caption', () => {
  test('names the deck and the page, a slide for slides', () => {
    const card = deckCard()
    assert.equal(pageCaption(card, 2), 'Lecture 4 · Page 3')
    assert.equal(pageCaption({ ...card, deck: { ...card.deck, kind: 'pptx' } }, 0), 'Lecture 4 · Slide 1')
  })

  test('an unnamed deck is a deck, and a long name is cut but keeps the page', () => {
    assert.equal(pageCaption({ ...deckCard(), text: '  ' }, 0), 'Deck · Page 1')
    const long = pageCaption({ ...deckCard(), text: 'x'.repeat(300) }, 0)
    assert.equal(Array.from(long).length, MAX_IMAGE_NAME)
    assert.ok(long.endsWith('… · Page 1'), long)
  })
})

describe('a page as a card', () => {
  test('is an image card of the page shown, captioned, beside its deck', () => {
    const deck = deckCard()
    const card = made(docOf(deck))
    const size = cardSize(deck.deck.slides[2].image, true)
    assert.deepEqual(card, {
      id: 'n',
      kind: 'image',
      image: deck.deck.slides[2].image,
      text: 'Lecture 4 · Page 3',
      caption: true,
      x: deck.x + deck.w + GAP,
      y: deck.y,
      w: size.w,
      h: size.h,
    })
    assert.equal(size.h - CAPTION_HEIGHT, Math.round((size.w * 1152) / 2048))
  })

  test('takes the page asked for, and finds room when the deck\'s side is taken', () => {
    const deck = deckCard()
    const beside = { id: 'b', x: deck.x + deck.w + GAP, y: deck.y, w: 300, h: 300, text: '' }
    const doc = docOf(deck, beside)
    const card = made(doc, { slide: 0 })
    assert.equal(card.text, 'Lecture 4 · Page 1')
    assert.equal(card.image.id, id(1))
    assert.ok(doc.cards.every((c) => !overlaps(card, box(c))), JSON.stringify(card))
  })

  test('lands centred where it is dropped', () => {
    const card = made(docOf(deckCard()), { slide: 1, at: { x: 1000, y: 800 } })
    assert.equal(card.x + card.w / 2, 1000)
    assert.equal(card.y + card.h / 2, 800)
  })

  test('keeps the page\'s text, so find can search it', () => {
    const lines = [[0.1, 0.1, 0.5, 0.05, 'Fair trade']]
    const deck = deckCard()
    const withText = { ...deck, deck: { ...deck.deck, slides: [slide(1), { ...slide(2), lines }] } }
    assert.deepEqual(made(docOf(withText), { slide: 1 }).lines, lines)
    assert.equal('lines' in made(docOf(withText), { slide: 0 }), false)
  })

  test('is nothing for a card that is no deck, or a page it lacks', () => {
    const doc = docOf(deckCard(), { id: 'note', x: 0, y: 0, w: 200, text: 'Hi' })
    assert.equal(pageCard(doc, 'note', {}, [], () => 'n'), null)
    assert.equal(pageCard(doc, 'gone', {}, [], () => 'n'), null)
    assert.equal(made(doc, { slide: 9 }), null)
  })
})
