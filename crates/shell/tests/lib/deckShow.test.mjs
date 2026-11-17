// Presenting a deck (`features/canvas/lib/deckShow.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { emptyDoc } from '../../src/features/canvas/lib/canvas.ts'
import { deckCard } from '../../src/features/canvas/lib/canvasDeck.ts'
import { showKey, showStep, soleDeck } from '../../src/features/canvas/lib/deckShow.ts'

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

describe('stepping through slides', () => {
  test('stops at either end', () => {
    assert.equal(showStep(0, 3, 'next'), 1)
    assert.equal(showStep(2, 3, 'next'), 2)
    assert.equal(showStep(1, 3, 'back'), 0)
    assert.equal(showStep(0, 3, 'back'), 0)
    assert.equal(showStep(1, 3, 'first'), 0)
    assert.equal(showStep(0, 3, 'last'), 2)
  })

  test('keeps within a deck that shrank', () => {
    assert.equal(showStep(7, 3, 'next'), 2)
    assert.equal(showStep(7, 3, 'back'), 2)
    assert.equal(showStep(0, 0, 'last'), 0)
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
