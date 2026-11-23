// Text folded for find, with where each match lies in the text it came from (`features/canvas/lib/textFind.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import * as find from '../../src/features/canvas/lib/textFind.ts'

const places = (text, query) => find.placesIn(find.foldText(text), find.foldQuery(query))

describe('folding text for find', () => {
  test('sets case and accents aside', () => {
    assert.equal(find.foldText('Zürich Café').text, 'zurich cafe')
    assert.equal(find.foldText('Hello World').text, 'hello world')
  })

  test('reads any run of white space as one space', () => {
    assert.equal(find.foldText('a  \n\tb').text, 'a b')
    assert.equal(find.foldText('A  b').text, 'a b')
    assert.equal(find.foldQuery('  Zü   x '), ' zu x ')
  })

  test('makes nothing of a blank query', () => {
    for (const q of ['', '   ', '\n']) assert.equal(find.foldQuery(q), '')
  })
})

describe('where matches lie', () => {
  test('in plain text, each in turn and never overlapping', () => {
    assert.deepEqual(places('Trade and trade', 'trade'), [
      [0, 5],
      [10, 15],
    ])
    assert.deepEqual(places('aaaa', 'aa'), [
      [0, 2],
      [2, 4],
    ])
    assert.deepEqual(places('abc', 'x'), [])
  })

  test('in the text as written, around accents, spaces and wide characters', () => {
    assert.deepEqual(places('ZÜRICH', 'uri'), [[1, 4]])
    assert.deepEqual(places('Zürich', 'zu'), [[0, 3]])
    assert.deepEqual(places('Zürich', 'uri'), [[1, 5]])
    assert.deepEqual(places('one  \n two', 'one two'), [[0, 10]])
    assert.deepEqual(places('😀Ab 😀', 'ab 😀'), [[2, 7]])
    assert.deepEqual(places('한국', '국'), [[1, 2]])
  })

  test('stops at the most asked for', () => {
    assert.deepEqual(find.placesIn(find.foldText('a a a a'), 'a', 2), [
      [0, 1],
      [2, 3],
    ])
  })
})

describe('pieces joined into one text', () => {
  test('the piece that holds an offset, or the gap after it', () => {
    const starts = [0, 3, 7]
    assert.deepEqual([0, 2, 3, 6, 7, 10].map((at) => find.pieceAt(starts, at)), [0, 0, 1, 1, 2, 2])
    assert.equal(find.pieceAt([0], 5), 0)
  })
})
