// How parts of a slide come and go while presenting (`features/canvas/lib/deckMotion.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { motionFrames, partMotion, transitionFrames } from '../../src/features/canvas/lib/deckMotion.ts'

const image = { id: 'a'.repeat(32), w: 400, h: 200 }
/** A part a fifth of the slide across, a tenth down, from (0.2, 0.3). */
const box = [0.2, 0.3, 0.2, 0.1]
const fade = { effect: 'fade', at: 250, dur: 500 }

describe('which parts move at a step', () => {
  const layer = { image, at: box, from: 1, until: 3, enter: fade, leave: { ...fade, at: 0 } }

  test('a part comes at its first step and goes at its last', () => {
    assert.deepEqual(partMotion(layer, 1), { motion: fade, entering: true })
    assert.deepEqual(partMotion(layer, 3), { motion: { ...fade, at: 0 }, entering: false })
    assert.equal(partMotion(layer, 2), null)
    assert.equal(partMotion(layer, 0), null)
  })

  test('a part the slide brings on arriving moves at the first step', () => {
    assert.deepEqual(partMotion({ image, at: box, from: 0, enter: fade }, 0), { motion: fade, entering: true })
  })

  test('a part without an effect just shows or hides', () => {
    assert.equal(partMotion({ image, at: box, from: 0, until: 2 }, 0), null)
    assert.equal(partMotion({ image, at: box, from: 0, until: 2 }, 2), null)
  })
})

describe('the frames a part moves through', () => {
  const frames = (motion, entering, still = false) => motionFrames(motion, box, entering, still)

  test('timing starts after the click and holds the first frame until then', () => {
    const { timing } = frames(fade, true)
    assert.deepEqual(timing, { delay: 250, duration: 500, fill: 'backwards', easing: 'linear' })
  })

  test('a fade comes in from nothing and goes, staying shown until it is gone', () => {
    assert.deepEqual(frames(fade, true).frames, [{ opacity: 0 }, { opacity: 1 }])
    assert.deepEqual(frames(fade, false).frames, [
      { opacity: 1, visibility: 'visible' },
      { opacity: 0, visibility: 'visible' },
    ])
  })

  test('an appearance shows or hides at once when its time comes', () => {
    const appear = { effect: 'appear', at: 400, dur: 1 }
    const coming = frames(appear, true)
    assert.equal(coming.timing.duration, 0)
    assert.equal(coming.timing.delay, 400)
    assert.deepEqual(coming.frames, [{ visibility: 'hidden' }, { visibility: 'visible' }])
    assert.deepEqual(frames(appear, false).frames, [{ visibility: 'visible' }, { visibility: 'visible' }])
  })

  test('a fly starts or ends just past the slide edge it names', () => {
    const fly = (side, entering) => frames({ effect: 'fly', side, at: 0, dur: 500 }, entering).frames
    // From the left: its right edge at the slide's left, (0.2 + 0.2) / 0.2 widths away.
    assert.deepEqual(fly([-1, 0], true), [{ transform: 'translate(-200%, 0%)' }, { transform: 'translate(0%, 0%)' }])
    // To the bottom right: its top left at the slide's bottom right corner.
    assert.deepEqual(fly([1, 1], false), [
      { transform: 'translate(0%, 0%)', visibility: 'visible' },
      { transform: 'translate(400%, 700%)', visibility: 'visible' },
    ])
    assert.deepEqual(fly([0, -1], true)[0], { transform: 'translate(0%, -400%)' })
  })

  test('a wipe shows from the side it names, and hides from it', () => {
    const wipe = (side, entering) => frames({ effect: 'wipe', side, at: 0, dur: 500 }, entering).frames
    assert.deepEqual(wipe([0, 1], true), [{ clipPath: 'inset(100% 0% 0% 0%)' }, { clipPath: 'inset(0% 0% 0% 0%)' }])
    assert.deepEqual(wipe([-1, 0], true)[0], { clipPath: 'inset(0% 100% 0% 0%)' })
    assert.deepEqual(wipe([0, 1], false)[1], { clipPath: 'inset(0% 0% 100% 0%)', visibility: 'visible' })
    assert.deepEqual(wipe([1, 0], false)[1], { clipPath: 'inset(0% 100% 0% 0%)', visibility: 'visible' })
  })

  test('a zoom grows or shrinks about its middle, fading when it says so', () => {
    const zoom = { effect: 'zoom', scale: 0, fade: true, at: 0, dur: 500 }
    assert.deepEqual(frames(zoom, true).frames, [
      { transform: 'scale(0)', opacity: 0 },
      { transform: 'scale(1)', opacity: 1 },
    ])
    assert.deepEqual(frames({ ...zoom, scale: 4, fade: false }, false).frames[1], { transform: 'scale(4)', visibility: 'visible' })
  })

  test('with motion reduced, what would move fades instead', () => {
    for (const motion of [
      { effect: 'fly', side: [0, 1], at: 100, dur: 600 },
      { effect: 'wipe', side: [0, 1], at: 100, dur: 600 },
      { effect: 'zoom', scale: 0, fade: false, at: 100, dur: 600 },
    ]) {
      const played = frames(motion, true, true)
      assert.deepEqual(played.frames, [{ opacity: 0 }, { opacity: 1 }], motion.effect)
      assert.equal(played.timing.duration, 600)
      assert.equal(played.timing.delay, 100)
    }
    assert.deepEqual(frames({ effect: 'appear', at: 0, dur: 1 }, true, true).frames[0], { visibility: 'hidden' })
  })
})

describe('the frames a slide comes on through', () => {
  test('a fade brings the new slide up over the old', () => {
    const { incoming, outgoing, timing } = transitionFrames({ effect: 'fade', dur: 700 }, false)
    assert.deepEqual(incoming, [{ opacity: 0 }, { opacity: 1 }])
    assert.equal(outgoing, null)
    assert.deepEqual(timing, { duration: 700, easing: 'linear' })
  })

  test('a push moves both slides the way it names, the new one from the far side', () => {
    const left = transitionFrames({ effect: 'push', toward: [-1, 0], dur: 1000 }, false)
    assert.deepEqual(left.incoming, [{ transform: 'translate(100%, 0%)' }, { transform: 'translate(0%, 0%)' }])
    assert.deepEqual(left.outgoing, [{ transform: 'translate(0%, 0%)' }, { transform: 'translate(-100%, 0%)' }])
    assert.equal(left.timing.easing, 'ease-in-out')
    const up = transitionFrames({ effect: 'push', toward: [0, -1], dur: 1000 }, false)
    assert.deepEqual(up.incoming[0], { transform: 'translate(0%, 100%)' })
    assert.deepEqual(up.outgoing[1], { transform: 'translate(0%, -100%)' })
  })

  test('a wipe shows the new slide from the edge it moves away from', () => {
    const left = transitionFrames({ effect: 'wipe', toward: [-1, 0], dur: 500 }, false)
    assert.deepEqual(left.incoming, [{ clipPath: 'inset(0% 0% 0% 100%)' }, { clipPath: 'inset(0% 0% 0% 0%)' }])
    assert.equal(left.outgoing, null)
    const down = transitionFrames({ effect: 'wipe', toward: [0, 1], dur: 500 }, false)
    assert.deepEqual(down.incoming[0], { clipPath: 'inset(0% 0% 100% 0%)' })
  })

  test('with motion reduced, a push or wipe fades instead', () => {
    for (const transition of [
      { effect: 'push', toward: [1, 0], dur: 900 },
      { effect: 'wipe', toward: [0, 1], dur: 900 },
    ]) {
      const played = transitionFrames(transition, true)
      assert.deepEqual(played.incoming, [{ opacity: 0 }, { opacity: 1 }], transition.effect)
      assert.equal(played.outgoing, null)
      assert.equal(played.timing.duration, 900)
    }
  })
})
