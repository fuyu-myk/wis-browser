// When focus mode's folded tab strip shows (`lib/stripReveal.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { HIDDEN, nextReveal } from '../../src/lib/stripReveal.ts'

const run = (events, held = false) => events.reduce((r, e) => nextReveal(r, e, held), HIDDEN)

describe('nextReveal', () => {
  test('resting on the top row or focusing a tab shows the strip', () => {
    assert.equal(run(['rest']).shown, true)
    assert.equal(run(['focus']).shown, true)
  })

  test('the pointer leaving the bar hides it', () => {
    assert.deepEqual(run(['rest', 'enter', 'leave']), HIDDEN)
  })

  test('a menu, rename or drag holds it open past the pointer leaving, until it lets go', () => {
    const left = nextReveal(run(['rest']), 'leave', true)
    assert.equal(left.shown, true)
    assert.deepEqual(nextReveal(left, 'release', true), left)
    assert.deepEqual(nextReveal(left, 'release', false), HIDDEN)
  })

  test('coming back to the bar before letting go keeps it shown', () => {
    const back = nextReveal(nextReveal(run(['rest']), 'leave', true), 'enter', true)
    assert.equal(nextReveal(back, 'release', false).shown, true)
  })

  test('focusing into the strip after the pointer left keeps it shown when let go', () => {
    const focused = nextReveal(nextReveal(run(['rest']), 'leave', true), 'focus', true)
    assert.equal(nextReveal(focused, 'release', false).shown, true)
  })

  test('letting go with the pointer still on the bar keeps it shown', () => {
    assert.equal(nextReveal(run(['rest']), 'release', false).shown, true)
  })

  test('Esc, a press elsewhere or the window losing focus hides it unless held', () => {
    assert.deepEqual(nextReveal(run(['rest']), 'dismiss', false), HIDDEN)
    assert.equal(nextReveal(run(['rest']), 'dismiss', true).shown, true)
  })

  test('nothing but a rest or focus shows a hidden strip', () => {
    for (const event of ['enter', 'leave', 'dismiss', 'release']) {
      assert.deepEqual(nextReveal(HIDDEN, event, false), HIDDEN, event)
      assert.equal(nextReveal(HIDDEN, event, true).shown, false, event)
    }
  })
})
