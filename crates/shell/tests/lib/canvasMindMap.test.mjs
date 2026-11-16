// Mind-map keys: where a new child or sibling card goes (`features/canvas/lib/canvasMindMap.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import * as canvas from '../../src/features/canvas/lib/canvas.ts'
import * as mind from '../../src/features/canvas/lib/canvasMindMap.ts'

const note = (id, x, y, w = 200) => ({ id, x, y, w, text: id })
const doc = (cards, edges = []) => ({ ...canvas.emptyDoc(), cards, edges })
const heightOf = () => 50
const edge = (from, to) => ({ id: `${from}-${to}`, from, to })

describe("a map's shape", () => {
  const map = doc([note('root', 0, 0), note('b', 280, 300), note('a', 280, 0)], [edge('root', 'b'), edge('root', 'a'), edge('ghost', 'a')])

  test('a card comes from the card an arrow leads in from', () => {
    assert.equal(mind.parentOf(map, 'a'), 'root')
    assert.equal(mind.parentOf(map, 'root'), null)
  })

  test("a card's children are the cards its arrows lead to, top first", () => {
    assert.deepEqual(
      mind.childrenOf(map, 'root').map((c) => c.id),
      ['a', 'b'],
    )
  })
})

describe('where a child goes', () => {
  test('the first goes right of its parent, level with its top', () => {
    assert.deepEqual(mind.childSpot(doc([note('root', 0, 0)]), 'root', heightOf), { x: 280, y: 0 })
  })

  test('the next goes under the lowest child', () => {
    const map = doc([note('root', 0, 0), note('a', 280, 0), note('b', 280, 100)], [edge('root', 'a'), edge('root', 'b')])
    assert.deepEqual(mind.childSpot(map, 'root', heightOf), { x: 280, y: 174 })
  })

  test('it moves down past cards in the way', () => {
    const map = doc([note('root', 0, 0), note('other', 300, 10)])
    assert.deepEqual(mind.childSpot(map, 'root', heightOf), { x: 280, y: 84 })
  })
})

describe('where a sibling goes', () => {
  test('under the card, past cards in the way', () => {
    assert.deepEqual(mind.siblingSpot(doc([note('a', 0, 0)]), 'a', heightOf), { x: 0, y: 74 })
    const crowded = doc([note('a', 0, 0), note('b', 0, 74), note('c', 100, 148)])
    assert.deepEqual(mind.siblingSpot(crowded, 'a', heightOf), { x: 0, y: 222 })
  })
})

describe('adding a card to a map', () => {
  const map = doc([note('root', 0, 0)])
  const card = { id: 'new', x: 280, y: 0, w: canvas.CARD_WIDTH, text: 'Idea' }

  test('joins it to its parent in the same change', () => {
    const next = mind.withMindCard(map, card, 'root')
    assert.deepEqual(
      next.cards.map((c) => c.id),
      ['root', 'new'],
    )
    assert.deepEqual(
      next.edges.map((e) => [e.from, e.to]),
      [['root', 'new']],
    )
  })

  test('stands alone without one', () => {
    assert.deepEqual(mind.withMindCard(map, card, null).edges, [])
  })
})

describe('moving the selection with the arrow keys', () => {
  const map = doc(
    [note('root', 0, 100), note('a', 280, 0), note('b', 280, 100), note('c', 280, 200), note('loose', 600, 100)],
    [edge('root', 'a'), edge('root', 'b'), edge('root', 'c')],
  )
  const step = (from, way, on = map) => mind.stepTo(on, from, way, heightOf)

  test('left goes to the parent, wherever it sits', () => {
    assert.equal(step('b', 'left'), 'root')
    const moved = { ...map, cards: map.cards.map((c) => (c.id === 'root' ? { ...c, x: 900 } : c)) }
    assert.equal(step('b', 'left', moved), 'root')
  })

  test('right goes to the child most level with the card', () => {
    assert.equal(step('root', 'right'), 'b')
  })

  test('up and down go to the sibling above and below', () => {
    assert.equal(step('b', 'up'), 'a')
    assert.equal(step('b', 'down'), 'c')
  })

  test('with no link that way, the nearest card that way', () => {
    assert.equal(step('b', 'right'), 'loose')
    assert.equal(step('loose', 'left'), 'b')
    const column = doc([note('top', 0, 0), note('mid', 0, 80), note('far', 0, 400), note('aside', 300, 160)])
    assert.equal(step('mid', 'down', column), 'far')
    assert.equal(step('mid', 'up', column), 'top')
  })

  test('nothing that way, or an unknown card, goes nowhere', () => {
    assert.equal(step('c', 'down'), null)
    assert.equal(step('a', 'up'), null)
    assert.equal(step('gone', 'left'), null)
  })
})
