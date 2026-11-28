// Launchpad scenes: the catalogue (`features/scenes/lib/catalogue.ts`) and how a pane's slice of the
// window-wide character grid is found (`features/scenes/lib/renderer.ts`).

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { describe, test } from 'node:test'

import { SCENE_LIST, optionValues, sceneById } from '../../src/features/scenes/lib/catalogue.ts'
import { fieldOf } from '../../src/features/scenes/lib/renderer.ts'

const RUST = readFileSync(new URL('../../../core/src/appearance/background.rs', import.meta.url), 'utf8')
const LIST_AT = RUST.indexOf('pub const SCENES')
const RUST_SCENES = [...RUST.slice(LIST_AT, RUST.indexOf('];', LIST_AT)).matchAll(/"([^"]+)"/g)].map((m) => m[1])
const rustCap = (name) => Number(RUST.match(new RegExp(`pub const ${name}: usize = (\\d+);`))[1])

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

describe('scene options', () => {
  /** What the Rust core accepts as a scene, option or choice id. */
  const ID = new RegExp(`^[a-z0-9-]{1,${rustCap('MAX_OPTION_ID')}}$`)

  test('each option sets its own one of the four values and offers distinct choices, all with short ids', () => {
    const withOptions = SCENE_LIST.filter((s) => s.options?.length)
    assert.ok(withOptions.length >= 4 && withOptions.length <= rustCap('MAX_OPTION_SCENES'))
    for (const s of SCENE_LIST) assert.match(s.id, ID)
    for (const s of withOptions) {
      assert.ok(s.options.length <= rustCap('MAX_SCENE_OPTIONS'), s.id)
      const slots = s.options.filter((o) => o.slot !== undefined).map((o) => o.slot)
      assert.equal(new Set(slots).size, slots.length, s.id)
      assert.equal(new Set(s.options.map((o) => o.id)).size, s.options.length, s.id)
      for (const o of s.options) {
        const at = `${s.id} ${o.id}`
        assert.match(o.id, ID)
        assert.ok(o.slot === undefined || (Number.isInteger(o.slot) && o.slot >= 0 && o.slot < 4), at)
        assert.ok(o.choices.length >= 2, at)
        assert.equal(new Set(o.choices.map((c) => c.id)).size, o.choices.length, at)
        assert.equal(new Set(o.choices.map((c) => c.value)).size, o.choices.length, at)
        for (const c of o.choices) {
          assert.match(c.id, ID)
          assert.ok(c.value >= 0 && c.value <= 1, `${at} ${c.id}`)
        }
      }
    }
  })

  test('the landmarks follow live weather at the places the Rust core asks about, Live first', () => {
    const rust = readFileSync(new URL('../../src-tauri/src/data/weather.rs', import.meta.url), 'utf8')
    const at = rust.indexOf('pub const WEATHER_PLACES')
    const places = [...rust.slice(at, rust.indexOf('];', at)).matchAll(/\("([^"]+)", (-?[\d.]+), (-?[\d.]+)\)/g)]
      .map(([, id, lat, lon]) => [id, Number(lat), Number(lon)])
    const weathered = SCENE_LIST.filter((s) => s.weather)
    assert.deepEqual(weathered.map((s) => [s.id, s.time.place.lat, s.time.place.lon]), places)
    for (const s of weathered) {
      const option = s.options.find((o) => o.id === 'weather')
      assert.equal(option?.slot, undefined, s.id)
      assert.deepEqual(option.choices.map((c) => c.id), ['live', 'seasonal'], s.id)
    }
    for (const s of SCENE_LIST.filter((s) => !s.weather)) assert.ok(!s.options?.some((o) => o.id === 'weather'), s.id)
  })

  test('the weather a landmark draws on Auto follows the live reading', () => {
    const auto = { 'marina-bay': 'clouds', 'golden-gate': 'fog', yosemite: 'mist', fuji: 'clouds' }
    for (const [scene, option] of Object.entries(auto)) {
      assert.equal(sceneById(scene).options.find((o) => o.id === option).choices[0].id, 'auto', scene)
    }
  })

  test('the page\'s own options give the shader nothing', () => {
    const gg = sceneById('golden-gate')
    assert.deepStrictEqual(optionValues(gg, { weather: 'seasonal', fog: 'light' }, false), [0.6, 0, 0, 0])
  })

  test('a still moment picks only real choices', () => {
    for (const s of SCENE_LIST) {
      for (const [option, choice] of Object.entries(s.time?.still.options ?? {})) {
        assert.ok(s.options?.find((o) => o.id === option)?.choices.some((c) => c.id === choice), `${s.id} ${option}`)
      }
    }
  })
})

describe('option values', () => {
  const choices = (...list) => list.map(([id, value]) => ({ id, label: id, value }))
  const scene = {
    id: 'test',
    name: 'Test',
    backdrop: 'linear-gradient(#000, #000)',
    load: async () => null,
    time: { place: { lat: 0, lon: 0, tz: 'UTC' }, still: { day: 1, hour: 12, t: 0, options: { fog: 'thick' } } },
    options: [
      { id: 'fog', label: 'Fog', slot: 0, choices: choices(['auto', 0], ['none', 0.25], ['thick', 1]) },
      { id: 'wind', label: 'Wind', slot: 2, choices: choices(['gentle', 0.1], ['gusty', 1]) },
    ],
  }

  test('an option left unset gives its first choice, and an unused value is zero', () => {
    assert.deepEqual(optionValues(scene, undefined, false), [0, 0, 0.1, 0])
  })

  test('a picked choice gives its value, and an unknown option or choice is passed over', () => {
    assert.deepEqual(optionValues(scene, { fog: 'none', wind: 'gusty' }, false), [0.25, 0, 1, 0])
    assert.deepEqual(optionValues(scene, { fog: 'lava', rain: 'on' }, false), [0, 0, 0.1, 0])
  })

  test('the still moment\'s own choices stand in for options left unset, never for picked ones', () => {
    assert.deepEqual(optionValues(scene, undefined, true), [1, 0, 0.1, 0])
    assert.deepEqual(optionValues(scene, { fog: 'none' }, true), [0.25, 0, 0.1, 0])
    assert.deepEqual(optionValues(scene, { fog: 'auto' }, true), [0, 0, 0.1, 0])
  })

  test('a scene without options gives four zeros', () => {
    assert.deepEqual(optionValues(sceneById('aurora'), { fog: 'thick' }, false), [0, 0, 0, 0])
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
