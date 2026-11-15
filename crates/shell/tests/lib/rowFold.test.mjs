// A closing sidebar row folds shut in one motion (`features/tabs/lib/rowFold.ts`).

import assert from 'node:assert/strict'
import { beforeEach, describe, test } from 'node:test'

import {
  ROW_FOLD_ID,
  ROW_FOLD_MS,
  foldFrames,
  foldRemaining,
  foldRow,
  riseAhead,
} from '../../src/features/tabs/lib/rowFold.ts'

const bodyClasses = new Set()
globalThis.document = { body: { classList: { contains: (c) => bodyClasses.has(c) } } }

beforeEach(() => bodyClasses.clear())

const BOX = { height: 30, paddingTop: 6, paddingBottom: 6, gap: 1 }

describe('the fold', () => {
  test('starts from the row as measured', () => {
    const [from] = foldFrames(BOX)
    assert.equal(from.height, '30px')
    assert.equal(from.paddingTop, '6px')
    assert.equal(from.paddingBottom, '6px')
    assert.equal(from.marginBottom, '0px')
    assert.equal(from.opacity, 1)
  })

  test('ends with no footprint at all, the gap after it included', () => {
    const frames = foldFrames(BOX)
    const to = frames[frames.length - 1]
    assert.equal(to.height, '0px')
    assert.equal(to.paddingTop, '0px')
    assert.equal(to.paddingBottom, '0px')
    assert.equal(to.marginBottom, '-1px')
    assert.equal(to.opacity, 0)
  })

  test('never holds the row at its content height', () => {
    for (const frame of foldFrames(BOX)) {
      if ('height' in frame) assert.equal(frame.minHeight, '0px')
    }
  })

  test('the row fades out before the space finishes closing', () => {
    const faded = foldFrames(BOX).find((f) => f.opacity === 0 && !('height' in f))
    assert.ok(faded)
    assert.ok(faded.offset > 0 && faded.offset < 1)
  })
})

describe('what a fold still takes up', () => {
  test('a fold yet to start takes its height and gap', () => {
    assert.equal(foldRemaining(30, 0, 1), 31)
  })

  test('a finished fold takes nothing', () => {
    assert.equal(foldRemaining(0, -1, 1), 0)
  })

  test('never below nothing', () => {
    assert.equal(foldRemaining(0, -3, 1), 0)
  })

  test('a row rises by the folds above it only', () => {
    const folds = [
      { top: 10, remaining: 31 },
      { top: 100, remaining: 20 },
      { top: 300, remaining: 31 },
    ]
    assert.equal(riseAhead(200, folds), 51)
    assert.equal(riseAhead(5, folds), 0)
    assert.equal(riseAhead(200, []), 0)
  })
})

function fakeRow() {
  const animations = []
  return {
    animations,
    parentElement: { gap: '1px' },
    // Mid-spawn the row is scaled, so its rect reads short.
    getBoundingClientRect: () => ({ height: 21 }),
    getAnimations: () => animations,
    animate(frames, options) {
      const anim = { frames, options, id: '' }
      animations.push(anim)
      return anim
    },
  }
}

const read = (el) =>
  el.gap !== undefined
    ? { rowGap: el.gap }
    : { height: '30px', paddingTop: '6px', paddingBottom: '6px' }

describe('folding a row', () => {
  test('full motion folds it from its layout height and holds the end', () => {
    const row = fakeRow()
    assert.equal(foldRow(row, read), 'fold')
    const [anim] = row.animations
    assert.equal(anim.id, ROW_FOLD_ID)
    assert.equal(anim.options.duration, ROW_FOLD_MS)
    assert.equal(anim.options.fill, 'forwards')
    assert.deepEqual(anim.frames, foldFrames(BOX))
  })

  test('reduced motion only fades it, leaving its space', () => {
    bodyClasses.add('motion-reduced')
    const row = fakeRow()
    assert.equal(foldRow(row, read), 'fade')
    const [anim] = row.animations
    assert.ok(anim.frames.every((f) => !('height' in f)))
    assert.equal(anim.frames[anim.frames.length - 1].opacity, 0)
    assert.equal(anim.options.fill, 'forwards')
  })

  test('motion off folds it at once', () => {
    bodyClasses.add('motion-off')
    const row = fakeRow()
    assert.equal(foldRow(row, read), 'fold')
    assert.equal(row.animations[0].options.duration, 0)
  })

  test('a row already folding is left to finish', () => {
    const row = fakeRow()
    foldRow(row, read)
    assert.equal(foldRow(row, read), null)
    assert.equal(row.animations.length, 1)
  })
})
