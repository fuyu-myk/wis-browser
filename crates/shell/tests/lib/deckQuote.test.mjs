// Quoting a slide's text into its notes (`features/canvas/lib/deckQuote.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { addQuote, lineFont, quoteOf, quoteSpot } from '../../src/features/canvas/lib/deckQuote.ts'

/** Lines a row apart, as `text` at each top. */
const rows = (...texts) => texts.map((text, i) => [0.1, 0.1 + i * 0.1, 0.5, 0.05, text])
const LINES = rows('Alpha beta', 'Gamma', 'Delta epsilon')
const RATIO = 4 / 3
const all = (lines) => quoteOf(lines, RATIO, { line: 0, offset: 0 }, { line: lines.length - 1, offset: 999 })?.text

describe('quoteOf', () => {
  test('takes part of one line', () => {
    assert.deepEqual(quoteOf(rows('Hello world'), RATIO, { line: 0, offset: 6 }, { line: 0, offset: 11 }), {
      text: 'world',
      first: 0,
      last: 0,
    })
  })

  test('reads in order whichever way the selection ran', () => {
    const forward = quoteOf(LINES, RATIO, { line: 0, offset: 6 }, { line: 2, offset: 5 })
    const backward = quoteOf(LINES, RATIO, { line: 2, offset: 5 }, { line: 0, offset: 6 })
    assert.deepEqual(forward, { text: 'beta\nGamma\nDelta', first: 0, last: 2 })
    assert.deepEqual(backward, forward)
  })

  test('leaves out a line the selection only touches', () => {
    assert.deepEqual(quoteOf(LINES, RATIO, { line: 0, offset: 0 }, { line: 1, offset: 0 }), {
      text: 'Alpha beta',
      first: 0,
      last: 0,
    })
    assert.deepEqual(quoteOf(LINES, RATIO, { line: 0, offset: 10 }, { line: 2, offset: 5 }), {
      text: 'Gamma\nDelta',
      first: 1,
      last: 2,
    })
  })

  test('is null for an empty or blank selection', () => {
    assert.equal(quoteOf(LINES, RATIO, { line: 1, offset: 2 }, { line: 1, offset: 2 }), null)
    assert.equal(quoteOf(rows('a    b'), RATIO, { line: 0, offset: 2 }, { line: 0, offset: 4 }), null)
    assert.equal(quoteOf([], RATIO, { line: 0, offset: 0 }, { line: 0, offset: 1 }), null)
  })

  test('collapses runs of white space, line breaks included', () => {
    assert.equal(all(rows('  Big   gap \n here ')), 'Big gap here')
  })

  test('keeps points inside the lines', () => {
    assert.equal(quoteOf(LINES, RATIO, { line: -3, offset: -1 }, { line: 9, offset: 99 })?.text, 'Alpha beta\nGamma\nDelta epsilon')
  })

  test('takes a line to its end from the furthest offset, and keeps surrogate pairs whole', () => {
    assert.equal(quoteOf(rows('Go 🚀 now'), RATIO, { line: 0, offset: 3 }, { line: 0, offset: Number.MAX_SAFE_INTEGER })?.text, '🚀 now')
    assert.equal(quoteOf(rows('Go 🚀 now'), RATIO, { line: 0, offset: 3 }, { line: 0, offset: 5 })?.text, '🚀')
  })

  test('joins pieces of one row, with a space only where the slide shows a gap', () => {
    const title = [
      [0.303, 0.475, 0.223, 0.056, 'Role of the F'],
      [0.525, 0.475, 0.377, 0.056, 'air Work Commission'],
      [0.255, 0.532, 0.033, 0.056, 'in'],
      [0.297, 0.532, 0.653, 0.056, 'the 4 yearly review'],
    ]
    assert.equal(all(title), 'Role of the Fair Work Commission\nin the 4 yearly review')
    const bullets = [
      [0.043, 0.285, 0.017, 0.028, '➢'],
      [0.214, 0.285, 0.056, 0.028, 'annual'],
      [0.274, 0.285, 0.044, 0.028, 'leave'],
    ]
    assert.equal(all(bullets), '➢ annual leave')
  })

  test('keeps a space the text itself ends a piece with', () => {
    assert.equal(all([[0.1, 0.2, 0.2, 0.05, 'annual '], [0.3, 0.2, 0.1, 0.05, 'leave']]), 'annual leave')
    assert.equal(all([[0.1, 0.2, 0.2, 0.05, 'annual'], [0.3, 0.2, 0.1, 0.05, ' leave']]), 'annual leave')
  })
})

describe('addQuote', () => {
  test('starts empty notes with the quote', () => {
    assert.equal(addQuote('', 'beta\nGamma'), '> beta\n> Gamma')
    assert.equal(addQuote('  \n', 'beta'), '> beta')
  })

  test('adds the quote as its own block after the notes', () => {
    assert.equal(addQuote('Intro\n\n', 'beta'), 'Intro\n\n> beta')
    assert.equal(addQuote('> earlier', 'later'), '> earlier\n\n> later')
  })

  test('leaves the notes alone for a blank quote', () => {
    assert.equal(addQuote('Intro', ' \n '), 'Intro')
  })
})

describe('lineFont', () => {
  test('sizes text so it spans the line, its line box as tall as the line', () => {
    // On a 4:3 slide 300 px tall, a line half the width spans 200 px; text 2.5 px wide at a 1px font needs 80px.
    const font = lineFont([0.1, 0.1, 0.5, 0.1, 'x'], 4 / 3, 2.5)
    assert.ok(font !== null)
    assert.ok(Math.abs(font.size * 300 - 80) < 1e-9)
    assert.ok(Math.abs(font.size * font.leading * 300 - 30) < 1e-9)
  })

  test('is null for a line with no size or text with no width', () => {
    assert.equal(lineFont([0.1, 0.1, 0.5, 0, 'x'], 1, 2), null)
    assert.equal(lineFont([0.1, 0.1, 0, 0.1, 'x'], 1, 2), null)
    assert.equal(lineFont([0.1, 0.1, 0.5, 0.1, 'x'], 1, 0), null)
    assert.equal(lineFont([0.1, 0.1, 0.5, 0.1, 'x'], 1, Number.NaN), null)
  })
})

describe('quoteSpot', () => {
  const title = [0.125, 0.25, 0.75, 0.125, 'A title across the slide']
  const body = [0.25, 0.5, 0.5, 0.0625, 'Body']
  const footer = [0.0625, 0.875, 0.875, 0.0625, 'A footer across the slide']

  test('sits beside the last line quoted when the slide has room there', () => {
    assert.deepEqual(quoteSpot([title, body], 0, 1), { x: 0.75, y: 0.53125, side: 'beside' })
  })

  test('sits under a line too wide to sit beside', () => {
    assert.deepEqual(quoteSpot([title, body], 0, 0), { x: 0.125, y: 0.375, side: 'below' })
  })

  test('sits above the first line when the last is wide and at the foot of the slide', () => {
    assert.deepEqual(quoteSpot([title, footer], 0, 1), { x: 0.125, y: 0.25, side: 'above' })
  })

  test('stays on the slide when the quote fills it top to bottom', () => {
    assert.deepEqual(quoteSpot([[0.0625, 0.0625, 0.875, 0.875, 'All of it']], 0, 0), { x: 0.0625, y: 0.88, side: 'below' })
  })
})
