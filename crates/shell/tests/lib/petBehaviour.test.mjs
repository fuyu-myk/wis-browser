// How the launchpad animal moves and reacts (`features/launchpad-pet/lib/behaviour.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import {
  TUNING, fits, nextWake, pathClear, pickSpot, poke, pose, reseat, spawn, tick,
} from '../../src/features/launchpad-pet/lib/behaviour.ts'

const seeded = (seed = 7) => () => ((seed = (seed * 16807) % 2147483647) - 1) / 2147483646
const AREA = { cols: 200, rows: 120, w: 32, h: 24, obstacles: [{ x0: 70, y0: 50, x1: 130, y1: 70 }] }

/** Ticks every `step` ms for `ms`; returns the pet and the modes it went through. */
function run(pet, ms, { step = 33, area = AREA, rand = seeded(), still = false, from = pet.at } = {}) {
  const modes = [pet.mode]
  let now = from
  for (; now < from + ms; now += step) {
    pet = tick(pet, area, now, rand, still)
    if (modes.at(-1) !== pet.mode) modes.push(pet.mode)
  }
  return { pet, modes, now }
}
const centre = (p) => ({ x: p.x + AREA.w / 2, y: p.y + AREA.h / 2 })
const sitting = (over = {}) => ({ ...spawn(AREA, 0, seeded()), x: 10, y: 10, until: 1e9, nextBlink: 1e9, ...over })

describe('where it may stand', () => {
  test('a spot fits inside the area and off every obstacle, edges touching', () => {
    assert.ok(fits(AREA, 0, 0))
    assert.ok(fits(AREA, AREA.cols - 32, AREA.rows - 24))
    assert.ok(!fits(AREA, -1, 0))
    assert.ok(!fits(AREA, AREA.cols - 31, 0))
    assert.ok(!fits(AREA, 60, 40))
    assert.ok(fits(AREA, 38, 40))
    assert.ok(fits(AREA, 130, 50))
  })

  test('a picked spot always fits, and a score picks the best one sampled', () => {
    const rand = seeded(3)
    for (let i = 0; i < 50; i++) { const p = pickSpot(AREA, rand); assert.ok(p && fits(AREA, p.x, p.y)) }
    const right = pickSpot(AREA, seeded(5), (x) => x)
    assert.ok(right.x > AREA.cols - 70, String(right.x))
  })

  test('an animal the layout moved onto an obstacle or off the edge steps to the nearest free spot', () => {
    const onObstacle = sitting({ x: 80, y: 40, mode: 'nap' })
    const moved = reseat(onObstacle, AREA, 500)
    assert.ok(fits(AREA, moved.x, moved.y))
    assert.deepEqual([moved.x, moved.y], [80, 26])
    assert.deepEqual([moved.mode, moved.target], ['nap', null])
    const offEdge = reseat(sitting({ x: 190, y: 110 }), AREA, 500)
    assert.ok(fits(AREA, offEdge.x, offEdge.y))
    const fine = sitting({ x: 10, y: 10 })
    assert.equal(reseat(fine, AREA, 500), fine)
    assert.equal(reseat(onObstacle, { ...AREA, cols: 20 }, 500), onObstacle)
  })

  test('no spot is picked in an area too small for the animal', () => {
    assert.equal(pickSpot({ ...AREA, cols: 20 }, seeded()), null)
  })
})

describe('left alone', () => {
  test('it sits, then wanders to a spot at walking pace and sits again', () => {
    const pet = sitting({ until: 100 })
    const walking = tick(pet, AREA, 200, seeded(), false)
    assert.equal(walking.mode, 'walk')
    assert.equal(walking.speed, TUNING.walk)
    assert.ok(walking.target && fits(AREA, walking.target.x, walking.target.y))
    const { modes } = run(walking, 60000, { from: 233 })
    assert.deepEqual(modes.slice(0, 2), ['walk', 'sit'])
  })

  test('a wander only heads somewhere it can walk to without crossing an obstacle', () => {
    for (let seed = 1; seed < 40; seed++) {
      const pet = sitting({ x: 60, y: 22, until: 0 })
      const walking = tick(pet, AREA, 10, seeded(seed), false)
      assert.ok(pathClear(AREA, pet, walking.target), `${seed}: ${walking.target.x},${walking.target.y}`)
    }
  })

  test('a wander stays near where it was, and the sit after it lasts a few seconds', () => {
    for (let seed = 1; seed < 40; seed++) {
      const pet = sitting({ x: 100, y: 80, until: 0 })
      const walking = tick(pet, AREA, 10, seeded(seed), false)
      assert.ok(Math.hypot(walking.target.x - 100, walking.target.y - 80) <= TUNING.wanderReach * 1.2, String(seed))
      const rested = tick({ ...walking, x: walking.target.x, y: walking.target.y }, AREA, 5000, seeded(seed), false)
      assert.equal(rested.mode, 'sit')
      const earliest = 5000 + TUNING.sitMinMs
      assert.ok(rested.until >= earliest && rested.until <= earliest + TUNING.sitSpreadMs, String(seed))
    }
  })

  test('a step into an obstacle slides along it or stops, never through it', () => {
    let pet = { ...sitting(), x: 36, y: 40, mode: 'walk', speed: TUNING.walk, target: { x: 140, y: 52 } }
    for (let now = 0; now < 20000; now += 33) {
      pet = tick(pet, AREA, now, seeded(), false)
      assert.ok(fits(AREA, Math.round(pet.x), Math.round(pet.y)), `${pet.x},${pet.y}`)
    }
  })

  test('it naps once nobody has clicked for a while, and stays asleep', () => {
    const pet = sitting({ lastClick: 0 })
    assert.equal(tick(pet, AREA, TUNING.napAfter - 1, seeded(), false).mode, 'sit')
    const asleep = tick(pet, AREA, TUNING.napAfter + 1, seeded(), false)
    assert.equal(asleep.mode, 'nap')
    assert.equal(tick(asleep, AREA, TUNING.napAfter * 5, seeded(), false).mode, 'nap')
  })
})

describe('clicks', () => {
  test('a click close by startles it, then it runs off away from the click', () => {
    const pet = sitting({ x: 20, y: 80 })
    const click = centre(pet)
    const startled = poke(pet, AREA, click, 1000, seeded(), false)
    assert.equal(startled.mode, 'startle')
    assert.equal(startled.mark, '!')
    assert.equal(tick(startled, AREA, 1000 + TUNING.startleMs - 1, seeded(), false).mode, 'startle')
    const running = tick(startled, AREA, 1000 + TUNING.startleMs + 1, seeded(), false)
    assert.equal(running.mode, 'run')
    assert.equal(running.speed, TUNING.run)
    const away = (p) => Math.hypot(p.x + AREA.w / 2 - click.x, p.y + AREA.h / 2 - click.y)
    assert.ok(away(running.target) > away(pet) + 40)
  })

  test('a click far away calls it over to look, and it ends up facing the click with a ?', () => {
    const pet = sitting({ x: 10, y: 10 })
    const click = { x: 180, y: 110 }
    const coming = poke(pet, AREA, click, 1000, seeded(), false)
    assert.equal(coming.mode, 'look')
    assert.equal(coming.speed, TUNING.look)
    let there = coming
    for (let now = 1000; there.mode !== 'sit' && now < 30000; now += 33) there = tick(there, AREA, now, seeded(), false)
    assert.deepEqual([there.mode, there.mark, there.facing], ['sit', '?', 1])
    assert.ok(Math.hypot(centre(there).x - click.x, centre(there).y - click.y) < 30)
  })

  test('a click past an obstacle sends it leaping over, never landing on it, and on to the click', () => {
    const pet = sitting({ x: 90, y: 22 })
    const click = { x: 100, y: 110 }
    let p = poke(pet, AREA, click, 1000, seeded(), false)
    const modes = [p.mode]
    let now = 1000
    for (; p.mode !== 'sit' && now < 30000; now += 33) {
      p = tick(p, AREA, now, seeded(), false)
      if (modes.at(-1) !== p.mode) modes.push(p.mode)
      if (p.mode !== 'leap') assert.ok(fits(AREA, Math.round(p.x), Math.round(p.y)), `${p.mode} at ${p.x},${p.y}`)
    }
    assert.ok(modes.includes('leap'), modes.join('>'))
    assert.deepEqual([p.mode, p.mark], ['sit', '?'])
    assert.ok(Math.hypot(centre(p).x - click.x, centre(p).y - click.y) < 30)
  })

  test('a leap rises and comes back down, in the air for under a second', () => {
    const blocked = {
      ...sitting({ x: 90, y: 26 }), mode: 'look', speed: TUNING.look,
      target: { x: 90, y: 80 }, lookAt: { x: 100, y: 100 },
    }
    const leaping = tick(blocked, AREA, 1000, seeded(), false)
    assert.equal(leaping.mode, 'leap')
    assert.equal(pose(leaping, 1000).hop, 0)
    assert.equal(pose(leaping, 1000).pose, 'leap')
    const mid = leaping.leap.start + leaping.leap.ms / 2
    assert.ok(pose(leaping, mid).hop >= 4)
    assert.ok(leaping.leap.ms < 1000)
    assert.equal(nextWake(leaping, mid, false), 'frame')
    const landed = tick(leaping, AREA, leaping.leap.start + leaping.leap.ms + 1, seeded(), false)
    assert.equal(landed.mode, 'look')
    assert.ok(fits(AREA, landed.x, landed.y) && landed.y >= 70)
  })

  test('a click while it is in the air waits for it to land', () => {
    const blocked = {
      ...sitting({ x: 90, y: 26 }), mode: 'look', speed: TUNING.look,
      target: { x: 90, y: 80 }, lookAt: { x: 100, y: 100 },
    }
    const leaping = tick(blocked, AREA, 1000, seeded(), false)
    const poked = poke(leaping, AREA, { x: 5, y: 5 }, 1100, seeded(), false)
    assert.deepEqual([poked.mode, poked.leap, poked.lastClick], ['leap', leaping.leap, 1100])
  })

  test('a fleeing animal leaps over what is in its way too', () => {
    const running = { ...sitting({ x: 90, y: 26 }), mode: 'run', speed: TUNING.run, target: { x: 90, y: 80 } }
    assert.equal(tick(running, AREA, 1000, seeded(), false).mode, 'leap')
  })

  test('a far click wakes a napping animal, which comes over more slowly', () => {
    const asleep = sitting({ mode: 'nap' })
    const woken = poke(asleep, AREA, { x: 180, y: 110 }, 5000, seeded(), false)
    assert.equal(woken.mode, 'look')
    assert.equal(woken.speed, TUNING.wakeLook)
    assert.equal(woken.lastClick, 5000)
  })

  test('a click on top of a napping animal startles it awake', () => {
    const asleep = sitting({ mode: 'nap' })
    assert.equal(poke(asleep, AREA, centre(asleep), 5000, seeded(), false).mode, 'startle')
  })
})

describe('Reduce Motion', () => {
  test('waking from a nap under it leaves the animal ready to wander once motion is back', () => {
    const awake = tick({ ...sitting(), mode: 'nap', until: Infinity }, AREA, 1000, seeded(), true)
    assert.equal(awake.mode, 'sit')
    assert.ok(Number.isFinite(awake.until) && awake.until <= 1000 + TUNING.sitMinMs + TUNING.sitSpreadMs)
  })

  test('it stays put, never naps, and answers a click with a mark only', () => {
    const pet = sitting({ until: 0, lastClick: 0 })
    const { pet: after, modes } = run(pet, TUNING.napAfter * 2, { still: true, step: 500, from: 0 })
    assert.deepEqual(modes, ['sit'])
    assert.deepEqual([after.x, after.y], [pet.x, pet.y])
    const near = poke(after, AREA, centre(after), 1000, seeded(), true)
    assert.deepEqual([near.mode, near.mark, near.x], ['sit', '!', pet.x])
    const far = poke(after, AREA, { x: 0, y: 110 }, 1000, seeded(), true)
    assert.deepEqual([far.mode, far.mark, far.facing], ['sit', '?', -1])
  })
})

describe('poses and timing', () => {
  test('walking takes one frame per cell, so a step and a frame change land together', () => {
    const walk = { ...sitting(), mode: 'walk' }
    const frames = [0, 1, 2, 3, 4, 5].map((i) => pose({ ...walk, walked: i + 0.5 }, 0).index)
    assert.deepEqual(frames, [0, 1, 2, 3, 4, 5])
    assert.equal(pose({ ...walk, walked: 6.2 }, 0).index, 0)
    assert.equal(pose({ ...walk, walked: 0 }, 0).pose, 'walk')
  })

  test('a nap holds still, a blink closes the eyes, a startle hops', () => {
    const nap = { ...sitting(), mode: 'nap' }
    assert.deepEqual(pose(nap, 0), pose(nap, 987_654))
    assert.equal(pose(sitting({ blinkUntil: 500 }), 400).pose, 'blink')
    assert.equal(pose(sitting({ blinkUntil: 500 }), 600).pose, 'sit')
    const startled = { ...sitting(), mode: 'startle', until: 1000 }
    assert.ok(pose(startled, 700).hop > 0)
    assert.equal(pose(startled, 990).hop, 0)
  })

  test('it asks for frames only while moving, and otherwise wakes for the next thing it does', () => {
    assert.equal(nextWake({ ...sitting(), mode: 'walk' }, 0, false), 'frame')
    assert.equal(nextWake({ ...sitting(), mode: 'startle' }, 0, false), 'frame')
    assert.equal(nextWake(sitting({ until: 3000, nextBlink: 2000, lastClick: 0 }), 1000, false), 1000)
    assert.equal(nextWake({ ...sitting(), mode: 'nap' }, 100, false), null)
    assert.equal(nextWake({ ...sitting(), mode: 'nap' }, 100, true), null)
  })
})
