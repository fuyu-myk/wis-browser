// The night sky's starfield (`features/scenes/lib/starfield.ts`) and its data: where the stars stand for a place and
// moment, the turn to galactic coordinates, the place a time zone stands for, and the cells it draws for a pane.

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { FIGURES, STARS } from '../../src/features/scenes/data/stars.ts'
import { ZONES } from '../../src/features/scenes/data/zones.ts'
import { sceneById } from '../../src/features/scenes/lib/catalogue.ts'
import { siderealTime } from '../../src/features/scenes/lib/sky.ts'
import { placeOf } from '../../src/features/scenes/lib/place.ts'
import {
  LETTERS, altAz, bestSidereal, createStarfield, facingOf, galacticTurn, skyBasis, towards,
} from '../../src/features/scenes/lib/starfield.ts'

const RAD = Math.PI / 180
const COUNT = STARS.length / 4
const near = (a, b, eps, msg) => assert.ok(Math.abs(a - b) < eps, `${msg ?? ''} ${a} vs ${b}`)
const wrapped = (a) => Math.atan2(Math.sin(a), Math.cos(a))

const CATALOGUE = (() => {
  let ra = 0
  return Array.from({ length: COUNT }, (_, i) => {
    ra += STARS[i * 4]
    return [ra / 10, STARS[i * 4 + 1] / 10, STARS[i * 4 + 2] / 10, STARS[i * 4 + 3] / 10]
  })
})()
/** Right ascension, declination, magnitude and colour of star `i`, in degrees and units. */
const star = (i) => CATALOGUE[i]

/** Each name written in the cells: its letters, run together, and its row. */
function namesIn(cells, cols, rows) {
  const found = []
  for (let y = 0; y < rows; y++) {
    let word = '', lastX = -9
    for (let x = 0; x < cols; x++) {
      const o = (y * cols + x) * 4
      if (cells[o + 2] !== 255) continue
      if (x - lastX > 4 && word) {
        found.push({ word, y })
        word = ''
      }
      word += LETTERS[cells[o + 1]]
      lastX = x
    }
    if (word) found.push({ word, y })
  }
  return found
}

/** The textbook altitude and azimuth of a star from its hour angle. */
function classical(ra, dec, lat, lst) {
  const h = lst - ra
  const alt = Math.asin(Math.sin(lat) * Math.sin(dec) + Math.cos(lat) * Math.cos(dec) * Math.cos(h))
  const az = Math.atan2(-Math.sin(h), Math.cos(lat) * Math.tan(dec) - Math.sin(lat) * Math.cos(h))
  return [alt, (az + 2 * Math.PI) % (2 * Math.PI)]
}

describe('the star data', () => {
  test('holds the bright stars by right ascension, Sirius the brightest, and figures of real stars', () => {
    assert.equal(COUNT, 2887)
    let ra = 0, brightest = 0
    for (let i = 0; i < COUNT; i++) {
      assert.ok(STARS[i * 4] >= 0, `step ${i}`)
      ra += STARS[i * 4]
      assert.ok(Math.abs(STARS[i * 4 + 1]) <= 900 && STARS[i * 4 + 2] <= 55, `star ${i}`)
      if (STARS[i * 4 + 2] < STARS[brightest * 4 + 2]) brightest = i
    }
    assert.ok(ra < 3600)
    const [sra, sdec, mag] = star(brightest)
    near(sra, 101.3, 0.2, 'Sirius RA')
    near(sdec, -16.7, 0.2, 'Sirius Dec')
    assert.equal(mag, -1.5)
    assert.equal(FIGURES.length, 19)
    for (const [name, ends] of FIGURES) {
      assert.ok(ends.length >= 2 && ends.length % 2 === 0, name)
      for (const i of ends) assert.ok(Number.isInteger(i) && i >= 0 && i < COUNT, name)
    }
  })

  test('knows the principal place of each time zone', () => {
    assert.ok(Object.keys(ZONES).length >= 400)
    assert.deepEqual(ZONES['Asia/Singapore'], [1, 104])
    assert.deepEqual(ZONES['Australia/Sydney'], [-34, 151])
    assert.deepEqual(ZONES['America/Los_Angeles'], [34, -118])
    for (const [zone, [lat, lon]] of Object.entries(ZONES)) {
      assert.ok(Math.abs(lat) <= 90 && Math.abs(lon) <= 180, zone)
    }
  })
})

describe('where the stars stand', () => {
  test('agrees with the textbook altitude and azimuth for any place and moment', () => {
    for (const [lat, lst, ra, dec] of [[51.5, 10, 88.8, 7.4], [1.35, 250, 101.3, -16.7], [-33.9, 3, 279.2, 38.8],
      [37.8, 120, 37.9, 89.3], [64, 359, 310.4, 45.3], [-70, 200, 186.6, -63.1]]) {
      const basis = skyBasis(lat * RAD, lst * RAD)
      const [alt, az] = altAz(towards(ra * RAD, dec * RAD), basis)
      const [calt, caz] = classical(ra * RAD, dec * RAD, lat * RAD, lst * RAD)
      near(alt, calt, 1e-9, `alt ${lat} ${lst}`)
      near(wrapped(az - caz), 0, 1e-9, `az ${lat} ${lst}`)
    }
  })

  test('keeps the pole star at the latitude, due north, all night', () => {
    for (const lst of [0, 90, 200, 330]) {
      const [alt, az] = altAz(towards(37.95 * RAD, 89.26 * RAD), skyBasis(51.5 * RAD, lst * RAD))
      near(alt / RAD, 51.5, 0.8, `${lst}`)
      near(wrapped(az) / RAD, 0, 1.3, `${lst}`)
    }
  })

  test('turns the galactic centre and pole to where the Milky Way is drawn from', () => {
    const basis = skyBasis(-20 * RAD, 4.1)
    const turn = galacticTurn(basis)
    const apply = (v) => [0, 1, 2].map((r) => turn[r] * v[0] + turn[3 + r] * v[1] + turn[6 + r] * v[2])
    const enu = (ra, dec) => {
      const v = towards(ra * RAD, dec * RAD)
      return [basis.east, basis.north, basis.up].map((axis) => axis[0] * v[0] + axis[1] * v[1] + axis[2] * v[2])
    }
    apply(enu(266.405, -28.936)).forEach((c, i) => near(c, [1, 0, 0][i], 1e-4, `centre ${i}`))
    apply(enu(192.859, 27.128)).forEach((c, i) => near(c, [0, 0, 1][i], 1e-4, `pole ${i}`))
  })

  test('shows the Milky Way best around its centre from the tropics, facing south', () => {
    const lst = bestSidereal(1.35 * RAD, Math.PI)
    near(wrapped(lst - 266.4 * RAD) / RAD, 0, 30)
  })
})

describe('the view', () => {
  test('faces the equator on Auto, and each way the option names', () => {
    assert.equal(facingOf(0, 51.5), Math.PI)
    assert.equal(facingOf(0, 0), Math.PI)
    assert.equal(facingOf(0, -33.9), 0)
    for (const [value, deg] of [[0.25, 0], [0.5, 90], [0.75, 180], [1, 270]]) {
      near(facingOf(value, -33.9), deg * RAD, 1e-12, `${value}`)
    }
  })

  test('maps the scene options to those ways, and constellations off by default', () => {
    const [facing, figures] = sceneById('night-sky').options
    assert.deepEqual([facing.slot, figures.slot], [0, 1])
    assert.deepEqual(facing.choices.map((c) => facingOf(c.value, 10) / RAD), [180, 0, 90, 180, 270])
    assert.deepEqual(figures.choices.map((c) => [c.id, c.value > 0.5]), [['off', false], ['on', true]])
  })

  test('stands at the time zone\'s place, or on the equator at the zone\'s offset elsewhere', () => {
    const at = Date.parse('2026-07-01T00:00:00Z')
    assert.deepEqual(placeOf('Asia/Singapore', at), { lat: 1, lon: 104 })
    // The names WebKit reports for some system zones are older ones.
    assert.deepEqual(placeOf('Asia/Calcutta', at), placeOf('Asia/Kolkata', at))
    assert.deepEqual(placeOf('Asia/Calcutta', at), { lat: 23, lon: 88 })
    assert.deepEqual(placeOf('Asia/Katmandu', at), placeOf('Asia/Kathmandu', at))
    assert.deepEqual(placeOf('UTC', at), { lat: 0, lon: 0 })
    assert.deepEqual(placeOf('Etc/GMT-8', at), { lat: 0, lon: 120 })
    assert.deepEqual(placeOf('Etc/GMT+5', at), { lat: 0, lon: -75 })
    assert.deepEqual(placeOf('Etc/GMT-14', at), { lat: 0, lon: -150 })
    for (const odd of ['__proto__', 'constructor', 'Not/AZone', '']) {
      assert.deepEqual(placeOf(odd, at), { lat: 0, lon: 0 }, odd)
    }
  })
})

describe('the cells a pane draws', () => {
  const T0 = Date.parse('2026-01-15T14:00:00Z')
  const GRID = [183, 67]
  const whole = { grid: GRID, origin: [0, 0], size: GRID }
  const frame = (over) => ({ hour: 0, year: 0, sun: [0, 0], opts: [0, 0, 0, 0], now: T0, still: false, ...over })
  const cellsWith = (cells, k, pred) => {
    let n = 0
    for (let o = 0; o < cells.length; o += 4) if (pred(cells[o + k])) n++
    return n
  }

  test('draws the stars above the horizon, with the turn and the view for the shader', () => {
    const out = createStarfield('Asia/Singapore')(frame({ opts: [0.75, 0, 0, 0] }), whole)
    assert.equal(out.cells.length, GRID[0] * GRID[1] * 4)
    const hy = GRID[1] * 0.8
    assert.deepEqual(out.vec, [Math.PI, hy / (62 * RAD), hy, 0])
    const stars = cellsWith(out.cells, 0, (r) => r > 0)
    assert.ok(stars > 150 && stars < 1500, `${stars}`)
    for (let y = Math.ceil(hy + 1); y < GRID[1]; y++) {
      for (let x = 0; x < GRID[0]; x++) assert.equal(out.cells[(y * GRID[0] + x) * 4], 0, `${x} ${y}`)
    }
    const lst = siderealTime(T0, 104)
    assert.deepEqual([...out.mat], [...galacticTurn(skyBasis(1 * RAD, lst))])
  })

  test('puts Sirius in the cell its altitude and azimuth give, at full brightness and in its colour', () => {
    // Sirius due south over London, low.
    const at = Date.parse('2026-01-15T00:07:00Z')
    const out = createStarfield('Europe/London')(frame({ now: at }), whole)
    let sirius = 0
    for (let i = 0; i < COUNT; i++) if (STARS[i * 4 + 2] < STARS[sirius * 4 + 2]) sirius = i
    const [ra, dec, , colour] = star(sirius)
    const [alt, az] = classical(ra * RAD, dec * RAD, 52 * RAD, siderealTime(at, 0))
    assert.ok(alt > 0.3, `${alt}`)
    const perRad = (GRID[1] * 0.8) / (62 * RAD)
    const x = Math.floor(GRID[0] / 2 + wrapped(az - Math.PI) * perRad * (12 / 7))
    const y = Math.floor(GRID[1] * 0.8 - alt * perRad)
    const o = (y * GRID[0] + x) * 4
    assert.equal(out.cells[o], 255, `${x} ${y}`)
    assert.equal(out.cells[o + 1], Math.round(((colour + 0.3) / 2.3) * 255))
  })

  test('spreads a star\'s glow over its four nearest cells, centred on the star itself', () => {
    let sirius = 0
    for (let i = 0; i < COUNT; i++) if (STARS[i * 4 + 2] < STARS[sirius * 4 + 2]) sirius = i
    const [ra, dec] = star(sirius)
    const perRad = (GRID[1] * 0.8) / (62 * RAD)
    for (let minute = 0; minute < 4; minute++) {
      const at = Date.parse('2026-01-15T00:07:00Z') + minute * 60_000
      const out = createStarfield('Europe/London')(frame({ now: at }), whole)
      const [alt, az] = classical(ra * RAD, dec * RAD, 52 * RAD, siderealTime(at, 0))
      const fx = GRID[0] / 2 + wrapped(az - Math.PI) * perRad * (12 / 7), fy = GRID[1] * 0.8 - alt * perRad
      let sum = 0, cx = 0, cy = 0
      for (let gy = Math.floor(fy) - 1; gy <= Math.floor(fy) + 1; gy++) {
        for (let gx = Math.floor(fx) - 1; gx <= Math.floor(fx) + 1; gx++) {
          const a = out.cells[(gy * GRID[0] + gx) * 4 + 3]
          sum += a
          cx += a * (gx + 0.5)
          cy += a * (gy + 0.5)
        }
      }
      near(cx / sum, fx, 0.08, `glow x at ${minute}`)
      near(cy / sum, fy, 0.08, `glow y at ${minute}`)
    }
  })
  test('keeps the brightest of the stars that share a cell', () => {
    const at = Date.parse('2026-08-15T14:00:00Z')
    const out = createStarfield('Asia/Singapore')(frame({ now: at }), whole)
    const basis = skyBasis(1 * RAD, siderealTime(at, 104)), perRad = (GRID[1] * 0.8) / (62 * RAD)
    const brightest = new Map()
    let shared = 0
    for (let i = 0; i < COUNT; i++) {
      const [ra, dec, mag] = star(i)
      const [alt, az] = altAz(towards(ra * RAD, dec * RAD), basis)
      const x = Math.floor(GRID[0] / 2 + wrapped(az - Math.PI) * perRad * (12 / 7))
      const y = Math.floor(GRID[1] * 0.8 - alt * perRad)
      if (alt < -0.02 || x < 0 || x >= GRID[0] || y < 0 || y >= GRID[1]) continue
      const w = Math.pow(Math.min(1, Math.max(0, (5.8 - mag) / 6)), 1.2) * Math.min(1, Math.max(0.15, alt / 0.2))
      const o = (y * GRID[0] + x) * 4
      if (brightest.has(o)) shared++
      brightest.set(o, Math.max(brightest.get(o) ?? 0, Math.round(w * 255)))
    }
    assert.ok(shared >= 3, `${shared}`)
    for (const [o, r] of brightest) near(out.cells[o], r, 1.5, `cell ${o / 4}`)
  })

  test('keeps panes started apart on one sky, and starts again from the real moment after a pause', () => {
    const left = createStarfield('Asia/Singapore')
    left(frame({ now: T0 + 5e6 }), whole)
    left(frame({ now: T0 + 5e6 + 3000 }), whole)
    const right = createStarfield('Asia/Singapore')
    const later = T0 + 5e6 + 4000
    assert.deepEqual([...right(frame({ now: later }), whole).mat], [...left(frame({ now: later }), whole).mat])
    const turned = galacticTurn(skyBasis(1 * RAD, siderealTime(T0 + 5e6 + 4000 * 60, 104)))
    assert.deepEqual([...left(frame({ now: later }), whole).mat], [...turned])
    const back = T0 + 5e6 + 20_000
    const restarted = galacticTurn(skyBasis(1 * RAD, siderealTime(back, 104)))
    assert.deepEqual([...left(frame({ now: back }), whole).mat], [...restarted])
    const earlier = T0 + 4e6
    const before = left(frame({ now: earlier }), whole).mat
    assert.deepEqual([...before], [...galacticTurn(skyBasis(1 * RAD, siderealTime(earlier, 104)))])
  })

  test('turns a minute a second from the first frame, and shows the best moment when still', () => {
    const prepare = createStarfield('Asia/Singapore')
    prepare(frame(), whole)
    const later = prepare(frame({ now: T0 + 2000 }), whole)
    assert.deepEqual([...later.mat], [...galacticTurn(skyBasis(1 * RAD, siderealTime(T0 + 120_000, 104)))])
    const still = prepare(frame({ now: T0 + 9e6, still: true }), whole)
    assert.deepEqual([...still.mat], [...galacticTurn(skyBasis(1 * RAD, bestSidereal(1 * RAD, Math.PI)))])
  })

  test('keeps the last frame\'s cells until the sky has turned a step, the options change or the pane does', () => {
    const prepare = createStarfield('Asia/Singapore')
    const first = prepare(frame(), whole)
    assert.equal(prepare(frame({ now: T0 + 240 }), whole), first)
    const turned = prepare(frame({ now: T0 + 260 }), whole)
    assert.notEqual(turned, first)
    assert.deepEqual([...turned.mat], [...galacticTurn(skyBasis(1 * RAD, siderealTime(T0 + 250 * 60, 104)))])
    const figures = prepare(frame({ now: T0 + 300, opts: [0, 1, 0, 0] }), whole)
    assert.notEqual(figures, turned)
    const facing = prepare(frame({ now: T0 + 300, opts: [0.25, 1, 0, 0] }), whole)
    assert.notEqual(facing, figures)
    const at = (x) => ({ grid: GRID, origin: [x, 0], size: [90, 67] })
    const pane = prepare(frame({ now: T0 + 300, opts: [0.25, 1, 0, 0] }), at(10))
    assert.notEqual(pane, facing)
    assert.equal(pane.cells.length, 90 * 67 * 4)
    const moved = prepare(frame({ now: T0 + 300, opts: [0.25, 1, 0, 0] }), at(20))
    assert.notEqual(moved, pane)
    const still = prepare(frame({ now: T0 + 300, opts: [0.25, 1, 0, 0], still: true }), whole)
    assert.notEqual(still, moved)
    assert.equal(prepare(frame({ now: T0 + 9e6, opts: [0.25, 1, 0, 0], still: true }), whole), still)
  })

  test('draws figures and their names only when asked', () => {
    // Orion due south over London.
    const at = Date.parse('2026-01-15T22:50:00Z')
    const off = createStarfield('Europe/London')(frame({ now: at }), whole)
    assert.equal(cellsWith(off.cells, 2, (b) => b > 0), 0)
    const on = createStarfield('Europe/London')(frame({ now: at, opts: [0, 1, 0, 0] }), whole)
    assert.ok(cellsWith(on.cells, 2, (b) => b === 150) > 20)
    const letters = []
    for (let o = 0; o < on.cells.length; o += 4) if (on.cells[o + 2] === 255) letters.push(on.cells[o + 1])
    assert.ok(letters.length > 10)
    for (const l of letters) assert.ok(l >= 1 && l < LETTERS.length, `${l}`)
    const text = letters.map((l) => LETTERS[l]).join('')
    assert.ok(text.includes('ORION'), text)
    // Behind the view, to the north.
    for (const away of ['URSAMAJOR', 'CASSIOPEIA']) assert.ok(!text.includes(away), text)
    for (let o = 0; o < on.cells.length; o += 4) {
      if (on.cells[o + 2] === 150) assert.equal(on.cells[o], 0, `line over a star at ${o / 4}`)
    }
  })

  test('names only figures mostly in view, never over or against another name, a bright star or the pines', () => {
    const figures = new Map(FIGURES.map(([name, ends]) => [name.toUpperCase().replace(/ /g, ''), [...new Set(ends)]]))
    const sweep = [['Europe/London', 52, 0], ['Asia/Singapore', 1, 104], ['Australia/Sydney', -34, 151]]
    // A tall, narrow window too: there two names can compete for a row.
    for (const [cols, rows] of [GRID, [140, 90]]) {
      const grid = [cols, rows], pane = { grid, origin: [0, 0], size: grid }, perRad = (rows * 0.8) / (62 * RAD)
      for (const [tz, lat, lon] of sweep) {
        for (let k = 0; k < 120; k++) {
          const now = T0 + (k % 24) * 3_600_000, facing = [0, 0.25, 0.5, 0.75, 1][Math.floor(k / 24)]
          const basis = skyBasis(lat * RAD, siderealTime(now, lon))
          const inView = (i) => {
            const [alt, az] = altAz(towards(star(i)[0] * RAD, star(i)[1] * RAD), basis)
            const x = cols / 2 + wrapped(az - facingOf(facing, lat)) * perRad * (12 / 7)
            return alt >= 0.03 && x >= 0 && x < cols && rows * 0.8 - alt * perRad >= 0
          }
          const bare = createStarfield(tz)(frame({ now, opts: [facing, 0, 0, 0] }), pane).cells.slice()
          const out = createStarfield(tz)(frame({ now, opts: [facing, 1, 0, 0] }), pane).cells
          for (let o = 0; o < out.length; o += 4) {
            if (bare[o] >= 80) assert.ok(out[o] >= 80, `${tz} ${k}: a name over a bright star at ${o / 4}`)
          }
          for (const { word, y } of namesIn(out, cols, rows)) {
            const at = `${cols}x${rows} ${tz} ${k}: ${word} in row ${y}`
            assert.ok(figures.has(word), at)
            assert.ok(y < rows * 0.8 - 6, `${at}, among the pines`)
            assert.ok(figures.get(word).filter(inView).length * 2 >= figures.get(word).length, `${at}, out of view`)
          }
        }
      }
    }
  })

  test('gives a pane its own part of the window-wide grid, figures and names included', () => {
    const f = frame({ now: Date.parse('2026-01-15T22:50:00Z'), opts: [0, 1, 0, 0] })
    const all = createStarfield('Europe/London')(f, whole).cells
    for (const [x, y, w, h] of [[50, 10, 40, 30], [0, 0, 91, 67], [92, 0, 91, 67]]) {
      const part = createStarfield('Europe/London')(f, { grid: GRID, origin: [x, y], size: [w, h] }).cells
      assert.equal(part.length, w * h * 4)
      for (let r = 0; r < h; r++) {
        const from = ((y + r) * GRID[0] + x) * 4
        assert.deepEqual(part.subarray(r * w * 4, (r + 1) * w * 4), all.subarray(from, from + w * 4), `${x} ${r}`)
      }
    }
  })
})
