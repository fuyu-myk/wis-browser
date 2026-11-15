// How much the chrome may move under each motion tier (`lib/motion.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  effectiveMotion,
  motionOff,
  motionStill,
  scrollBehavior,
  sinkFromHere,
} from '../../src/lib/motion.ts'

const body = (...classes) => ({ classList: new Set(classes) })

test('full motion moves and glides', () => {
  assert.equal(motionStill(body()), false)
  assert.equal(motionOff(body()), false)
  assert.equal(scrollBehavior(body()), 'smooth')
})

test('reduced motion keeps fades but nothing moves', () => {
  assert.equal(motionStill(body('motion-reduced')), true)
  assert.equal(motionOff(body('motion-reduced')), false)
  assert.equal(scrollBehavior(body('motion-reduced')), 'auto')
})

test('motion off stops everything', () => {
  assert.equal(motionStill(body('motion-off')), true)
  assert.equal(motionOff(body('motion-off')), true)
  assert.equal(scrollBehavior(body('motion-off')), 'auto')
})

test('the OS preference turns full motion into reduced, never into off', () => {
  assert.equal(effectiveMotion('full', true), 'reduced')
  assert.equal(effectiveMotion('full', false), 'full')
  assert.equal(effectiveMotion('reduced', false), 'reduced')
  assert.equal(effectiveMotion('off', true), 'off')
})

const panel = () => {
  const props = new Map()
  return { props, style: { setProperty: (name, value) => props.set(name, value) } }
}

test('a sink starts from where the panel is, even partway through its entrance', () => {
  const el = panel()
  sinkFromHere(el, () => ({ transform: 'matrix(1, 0, 0, 1, 0, 312.5)', opacity: '0.67' }))
  assert.deepEqual(Object.fromEntries(el.props), {
    '--sink-from-transform': 'matrix(1, 0, 0, 1, 0, 312.5)',
    '--sink-from-opacity': '0.67',
  })
})

test('a panel at rest sinks from its resting pose', () => {
  const el = panel()
  sinkFromHere(el, () => ({ transform: 'none', opacity: '1' }))
  assert.equal(el.props.get('--sink-from-transform'), 'none')
  assert.equal(el.props.get('--sink-from-opacity'), '1')
})

test('no panel, nothing to pin', () => {
  assert.doesNotThrow(() => sinkFromHere(null, () => assert.fail('read without a panel')))
})
