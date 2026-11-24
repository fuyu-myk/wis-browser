// Launchpad scenes: the catalogue (`features/scenes/lib/catalogue.ts`) and how a pane's slice of the
// window-wide character grid is found (`features/scenes/lib/renderer.ts`).

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { describe, test } from 'node:test'

import { SCENE_LIST, sceneById } from '../../src/features/scenes/lib/catalogue.ts'
import { fieldOf } from '../../src/features/scenes/lib/renderer.ts'

const RUST = readFileSync(new URL('../../../core/src/appearance/background.rs', import.meta.url), 'utf8')
const LIST_AT = RUST.indexOf('pub const SCENES')
const RUST_SCENES = [...RUST.slice(LIST_AT, RUST.indexOf('];', LIST_AT)).matchAll(/"([^"]+)"/g)].map((m) => m[1])

describe('catalogue', () => {
  test('the scenes mirror SCENES in the Rust core, in order', () => {
    assert.ok(RUST_SCENES.length >= 1)
    assert.deepEqual(SCENE_LIST.map((s) => s.id), RUST_SCENES)
  })

  test('a scene is found by its id and nothing else is', () => {
    assert.equal(sceneById('aurora')?.name, 'Aurora over water')
    for (const id of ['', 'Aurora', 'aurora ', 'lava']) assert.equal(sceneById(id), null, id)
  })

  test('every scene has a backdrop for before its first frame', () => {
    for (const s of SCENE_LIST) assert.match(s.backdrop, /^linear-gradient\(/, s.id)
  })

  test('a scene that follows the clock has a real place and a still moment within the day and year', () => {
    const timed = SCENE_LIST.filter((s) => s.time)
    assert.ok(timed.length >= 1)
    for (const { id, time } of timed) {
      const { place, still } = time
      assert.ok(Math.abs(place.lat) <= 90 && Math.abs(place.lon) <= 180, id)
      assert.doesNotThrow(() => new Intl.DateTimeFormat('en-GB', { timeZone: place.tz }), id)
      assert.ok(still.day >= 1 && still.day <= 365 && still.hour >= 0 && still.hour < 24 && still.t >= 0, id)
    }
  })
})

describe('a pane’s slice of the grid', () => {
  const view = (width, offsetX = 0, hostWidth = width) =>
    ({ width, height: 600, hostWidth, hostHeight: 600, offsetX, offsetY: 0 })

  test('a lone pane covers the whole grid from its first cell', () => {
    assert.deepEqual(fieldOf(view(1280), 14, 24, 2), { grid: [183, 50], origin: [0, 0], size: [183, 50] })
  })

  test('side-by-side panes take adjacent slices of one grid, sharing the cell their edge cuts', () => {
    const left = fieldOf(view(640, 0, 1280), 14, 24, 2)
    const right = fieldOf(view(640, 640, 1280), 14, 24, 2)
    assert.deepEqual(left.grid, right.grid)
    assert.deepEqual(left.origin, [0, 0])
    assert.deepEqual(right.origin, [91, 0])
    assert.equal(left.origin[0] + left.size[0], 92)
    assert.equal(right.origin[0] + right.size[0], 183)
  })

  test('a pane never reaches outside the grid and always has a cell', () => {
    for (const offset of [900, 1400]) {
      const past = fieldOf(view(640, offset, 1280), 14, 24, 2)
      assert.ok(past.origin[0] + past.size[0] <= past.grid[0], `${offset}`)
    }
    const tiny = fieldOf({ width: 0, height: 0, hostWidth: 0, hostHeight: 0, offsetX: -5, offsetY: -5 }, 14, 24, 2)
    assert.deepEqual(tiny, { grid: [1, 1], origin: [0, 0], size: [1, 1] })
  })
})
