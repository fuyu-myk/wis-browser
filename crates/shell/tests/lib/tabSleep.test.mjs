// Whether a hidden background tab sleeps now (`lib/tabSleep.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { sleepVerdict } from '../../src/lib/tabSleep.ts'

const MIN = 60_000
const DELAY = 10 * MIN
const tab = (extra = {}) => ({ spared: false, busy: false, forced: false, since: null, ...extra })

describe('whether a hidden tab sleeps', () => {
  test('once hidden for the whole delay, its delay starting when first seen hidden', () => {
    assert.equal(sleepVerdict(tab(), 5, DELAY), 'start')
    assert.equal(sleepVerdict(tab({ since: 1 }), DELAY, DELAY), 'wait')
    assert.equal(sleepVerdict(tab({ since: 0 }), DELAY, DELAY), 'sleep')
  })

  test('never while at work, its delay starting again so it gets the whole delay once done', () => {
    assert.equal(sleepVerdict(tab({ busy: true, since: 0 }), 60 * MIN, DELAY), 'start')
    assert.equal(sleepVerdict(tab({ busy: true, forced: true, since: 0 }), 60 * MIN, DELAY), 'start')
    assert.equal(sleepVerdict(tab({ busy: true }), 0, DELAY), 'start')
  })

  test('never while playing or floating, keeping its delay', () => {
    assert.equal(sleepVerdict(tab({ spared: true, since: 0 }), 60 * MIN, DELAY), 'wait')
    assert.equal(sleepVerdict(tab({ spared: true, busy: true, since: 0 }), 60 * MIN, DELAY), 'wait')
    assert.equal(sleepVerdict(tab({ spared: true, forced: true }), 0, DELAY), 'wait')
    assert.equal(sleepVerdict(tab({ spared: true }), 0, DELAY), 'wait')
  })

  test('at once in a collapsed folder', () => {
    assert.equal(sleepVerdict(tab({ forced: true }), 0, DELAY), 'sleep')
    assert.equal(sleepVerdict(tab({ forced: true, since: 5 }), 6, DELAY), 'sleep')
  })
})
