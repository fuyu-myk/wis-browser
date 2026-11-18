// Presenting a deck (`features/canvas/lib/deckShow.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { emptyDoc } from '../../src/features/canvas/lib/canvas.ts'
import { deckCard } from '../../src/features/canvas/lib/canvasDeck.ts'
import { partShown, passes, showKey, showMove, soleDeck } from '../../src/features/canvas/lib/deckShow.ts'

const press = (key, mods = {}) => ({ key, metaKey: false, ctrlKey: false, altKey: false, ...mods })
const id = (n) => String(n).padStart(32, 'a')
const deck = (count) => ({ slides: Array.from({ length: count }, (_, i) => ({ image: { id: id(i), w: 1600, h: 900 } })) })

describe('keys while presenting', () => {
  test('move on, back and to either end', () => {
    for (const key of ['ArrowRight', 'ArrowDown', ' ', 'PageDown']) assert.equal(showKey(press(key)), 'next', key)
    for (const key of ['ArrowLeft', 'ArrowUp', 'PageUp']) assert.equal(showKey(press(key)), 'back', key)
    assert.equal(showKey(press('Home')), 'first')
    assert.equal(showKey(press('End')), 'last')
  })

  test('Escape leaves and F toggles full screen', () => {
    assert.equal(showKey(press('Escape')), 'leave')
    assert.equal(showKey(press('f')), 'full')
    assert.equal(showKey(press('F', { shiftKey: true })), 'full')
  })

  test('shortcuts with Cmd, Ctrl or Option are left to the page', () => {
    assert.equal(showKey(press('f', { metaKey: true })), null)
    assert.equal(showKey(press('ArrowRight', { ctrlKey: true })), null)
    assert.equal(showKey(press('Escape', { altKey: true })), null)
    assert.equal(showKey(press('a')), null)
    assert.equal(showKey(press('Enter')), null)
  })
})

describe('moving through slides and their builds', () => {
  const part = (from, until) => ({ image: { id: id(9), w: 10, h: 10 }, at: [0, 0, 1, 1], from, ...(until ? { until } : {}) })
  const plain = (n) => ({ image: { id: id(n), w: 1600, h: 900 } })
  const built = (n, steps) => ({ ...plain(n), build: { steps, base: { id: id(8), w: 1600, h: 900 }, layers: [part(1)] } })
  const slides = [plain(0), built(1, 2), plain(2)]
  const walk = (place, moves) => moves.reduce((p, move) => showMove(slides, p, move), place)

  test('next plays each build before the next slide, and stops at the end', () => {
    const seen = []
    let place = { at: 0, step: 0 }
    for (let i = 0; i < 6; i++) {
      place = showMove(slides, place, 'next')
      seen.push(`${place.at}.${place.step}`)
    }
    assert.deepEqual(seen, ['1.0', '1.1', '1.2', '2.0', '2.0', '2.0'])
  })

  test('back undoes a build, then shows the slide before complete', () => {
    assert.deepEqual(walk({ at: 1, step: 2 }, ['back']), { at: 1, step: 1 })
    assert.deepEqual(walk({ at: 2, step: 0 }, ['back']), { at: 1, step: 2 })
    assert.deepEqual(walk({ at: 1, step: 0 }, ['back', 'back']), { at: 0, step: 0 })
  })

  test('Home starts the deck and End shows its last slide complete', () => {
    const ended = [plain(0), built(1, 3)]
    assert.deepEqual(showMove(ended, { at: 0, step: 0 }, 'last'), { at: 1, step: 3 })
    assert.deepEqual(showMove(ended, { at: 1, step: 2 }, 'first'), { at: 0, step: 0 })
  })

  test('keeps within a deck that shrank', () => {
    assert.deepEqual(showMove(slides, { at: 7, step: 5 }, 'next'), { at: 2, step: 0 })
    assert.deepEqual(showMove(slides, { at: 1, step: 9 }, 'next'), { at: 2, step: 0 })
  })

  test('a part shows from its click until the click it leaves at', () => {
    assert.deepEqual([0, 1, 2, 3].map((step) => partShown(part(1, 3), step)), [false, true, true, false])
    assert.deepEqual([0, 5].map((step) => partShown(part(0), step)), [true, true])
  })
})

describe('the deck F presents', () => {
  const card = deckCard('d', { x: 0, y: 0 }, 'Deck', deck(2))
  const doc = { ...emptyDoc(), cards: [card, { ...card, id: 'e' }, { ...card, id: 'f', collapsed: { w: 1, h: 1 } }] }

  test('is the one card selected, when it is a deck', () => {
    assert.equal(soleDeck(doc, ['d']), 'd')
    assert.equal(soleDeck(doc, ['d', 'e']), null)
    assert.equal(soleDeck(doc, []), null)
    assert.equal(soleDeck(doc, ['missing']), null)
  })

  test('is not a folded deck or another card', () => {
    assert.equal(soleDeck(doc, ['f']), null)
    const note = { id: 'n', x: 0, y: 0, w: 200, text: 'Note' }
    assert.equal(soleDeck({ ...doc, cards: [note] }, ['n']), null)
    assert.equal(soleDeck({ ...doc, cards: [{ ...card, deck: { slides: [] } }] }, ['d']), null)
  })
})

describe('a slide’s transition', () => {
  const fade = { effect: 'fade', dur: 500 }
  const slides = [{ image: { id: id(0), w: 16, h: 9 } }, { image: { id: id(1), w: 16, h: 9 }, transition: fade }]
  const place = (at, step = 0) => ({ at, step })

  test('plays on moving on to a slide that has one', () => {
    assert.equal(passes(slides, place(0, 2), place(1), 'next'), true)
  })

  test('does not play for a click within a slide, a move back or a jump', () => {
    assert.equal(passes(slides, place(1), place(1, 1), 'next'), false)
    assert.equal(passes(slides, place(0), place(1), 'last'), false)
    assert.equal(passes(slides, place(1), place(0), 'back'), false)
    assert.equal(passes(slides, place(1), place(0), 'first'), false)
    assert.equal(passes(slides.toReversed(), place(0), place(1), 'next'), false)
  })
})
