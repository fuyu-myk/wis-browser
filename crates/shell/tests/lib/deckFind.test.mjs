// Find inside a reader or an extracted page (`features/canvas/lib/deckFind.ts`): the query's places in
// each page's text and then its notes, page by page.

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { MAX_FOUND } from '../../src/features/canvas/lib/tableFind.ts'
import * as find from '../../src/features/canvas/lib/deckFind.ts'

const image = { id: '0123456789abcdef0123456789abcdef', w: 1600, h: 900 }
const lines = [
  [0.1, 0.1, 0.05, 0.05, 'F'],
  [0.15, 0.1, 0.2, 0.05, 'air trade'],
  [0.1, 0.2, 0.3, 0.05, 'Trade routes'],
]
const slide = (extra = {}) => ({ image, ...extra })
const deck = (...slides) => ({ slides, kind: 'pptx' })
const search = (d, q) => find.findInDeck(d, q, find.pageCache())
const where = (found) => found.map((f) => ('mark' in f ? `${f.slide}:${f.mark.join(',')}` : `${f.slide}:n${f.note}`))

describe('what a reader find matches', () => {
  test('a page\'s text, pieces of a row read as the slide shows them', () => {
    assert.deepEqual(where(search(deck(slide({ lines })), 'fair').found), ['0:0,0,1,3'])
    assert.deepEqual(where(search(deck(slide({ lines })), 'TRADE').found), ['0:1,4,1,9', '0:2,0,2,5'])
  })

  test('across the rows of a page, without the spaces at either end', () => {
    assert.deepEqual(where(search(deck(slide({ lines })), 'trade trade').found), ['0:1,4,2,5'])
    assert.deepEqual(where(search(deck(slide({ lines })), ' routes').found), ['0:2,6,2,12'])
    assert.deepEqual(where(search(deck(slide({ lines })), 'trade ').found), ['0:1,4,1,9', '0:2,0,2,5'])
    assert.deepEqual(where(search(deck(slide({ lines })), ' trade').found), ['0:1,4,1,9', '0:2,0,2,5'])
  })

  test('then the page\'s notes, page by page', () => {
    const d = deck(slide({ lines, notes: '**Fair** point\n\n- fair one\n- two' }), slide({ notes: 'Unfair' }))
    assert.deepEqual(where(search(d, 'fair').found), ['0:0,0,1,3', '0:n0', '0:n1', '1:n0'])
  })

  test('notes as they show, never across their parts', () => {
    const notes = '- ab\n- cd\n\n> ef\n> gh\n\n| ij | kl |\n|---|---|\n| m | n |\n\nSee [the source](https://x.com)'
    const d = deck(slide({ notes }))
    for (const q of ['ab cd', 'ef gh', 'ij kl', 'x.com', '[', '|']) assert.deepEqual(search(d, q).found, [], q)
    assert.deepEqual(where(search(d, 'the source').found), ['0:n0'])
  })

  test('nothing for an empty query', () => {
    const d = deck(slide({ lines, notes: 'a  b' }))
    for (const q of ['', '   ']) assert.deepEqual(search(d, q), { found: [], more: false })
  })

  test('stops listing past the limit and says there were more', () => {
    const many = slide({ notes: 'a '.repeat(6000) })
    const found = search(deck(many, many), 'a')
    assert.equal(found.found.length, MAX_FOUND)
    assert.equal(found.more, true)
  })

  test('a page read once is searched again from the cache, and a changed one afresh', () => {
    const cache = find.pageCache()
    const first = slide({ lines, notes: 'Ana' })
    assert.deepEqual(where(find.findInDeck(deck(first), 'ana', cache).found), ['0:n0'])
    assert.deepEqual(where(find.findInDeck(deck(first), 'trade', cache).found), ['0:1,4,1,9', '0:2,0,2,5'])
    const changed = { ...first, notes: 'Ana and Anabel' }
    assert.deepEqual(where(find.findInDeck(deck(changed), 'ana', cache).found), ['0:n0', '0:n1'])
  })
})

describe('an extracted page', () => {
  test('is found in its own text, as page one', () => {
    const found = find.findInLines(lines, 16 / 9, 'trade', find.pageCache())
    assert.deepEqual(where(found.found), ['0:1,4,1,9', '0:2,0,2,5'])
    assert.equal(find.findInLines([], 16 / 9, 'trade', find.pageCache()).found.length, 0)
  })
})

describe('what a reader\'s notes show to find in', () => {
  test('a part per paragraph, heading, code block, list item, quote line and table cell', () => {
    const notes = [
      '# Head',
      'One **two**\nthree',
      '- [ ] buy\n  - nested',
      '> a\n> b',
      '| h |\n|---|\n| c |',
      '---',
      '```\nx  y\n```',
    ].join('\n\n')
    assert.deepEqual(find.notesParts(notes), ['Head', 'One two\nthree', 'buy', 'nested', 'a', 'b', 'h', 'c', 'x  y'])
  })
})

describe('where a reader find starts', () => {
  const found = [{ slide: 0, note: 0 }, { slide: 2, mark: [0, 0, 0, 1] }, { slide: 2, note: 0 }]

  test('at the first match on the page shown or after it', () => {
    assert.equal(find.pageStart(found, 0), 0)
    assert.equal(find.pageStart(found, 1), 1)
    assert.equal(find.pageStart(found, 2), 1)
  })

  test('back at the first page when none come after', () => {
    assert.equal(find.pageStart(found, 3), 0)
    assert.equal(find.pageStart([], 1), 0)
  })
})
