// The clock a scene follows (`features/scenes/lib/sky.ts`): the sun's position for a place and moment, and wall
// clock time in the place's own zone. Sunrise and sunset references are published almanac times, to the minute.

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { clockAt, clockFor, momentOf, sunPosition, wallClock, zonedToUtc } from '../../src/features/scenes/lib/sky.ts'

const DEG = Math.PI / 180
/** The sun's altitude at sunrise and sunset, allowing for refraction and its radius. */
const HORIZON = -0.833 * DEG
const at = (iso) => Date.parse(iso)

describe('the sun', () => {
  test('stands nearly overhead at noon on the equator at the equinox', () => {
    const [alt] = sunPosition(at('2026-03-20T12:00:00Z'), 0, 0)
    assert.ok(Math.abs(alt / DEG - 88.1) < 1.5, `${alt / DEG}`)
  })

  test('sets in Singapore at 7.14 pm on 21 March', () => {
    const before = sunPosition(at('2026-03-21T11:08:00Z'), 1.29, 103.85)[0]
    const after = sunPosition(at('2026-03-21T11:20:00Z'), 1.29, 103.85)[0]
    assert.ok(before > HORIZON && after < HORIZON, `${before / DEG} ${after / DEG}`)
  })

  test('rises over San Francisco at 5.48 am on 21 June, in the north-east, and is due south at solar noon', () => {
    const before = sunPosition(at('2026-06-21T12:42:00Z'), 37.77, -122.42)
    const after = sunPosition(at('2026-06-21T12:54:00Z'), 37.77, -122.42)
    assert.ok(before[0] < HORIZON && after[0] > HORIZON, `${before[0] / DEG} ${after[0] / DEG}`)
    assert.ok(Math.abs(after[1] / DEG - 58) < 4, `${after[1] / DEG}`)
    const noon = sunPosition(at('2026-06-21T20:12:00Z'), 37.77, -122.42)
    assert.ok(Math.abs(noon[1] / DEG - 180) < 5, `${noon[1] / DEG}`)
    assert.ok(Math.abs(noon[0] / DEG - 75.7) < 1, `${noon[0] / DEG}`)
  })
})

describe('wall clock at a place', () => {
  test('turns a local time into the instant, across daylight saving', () => {
    assert.equal(zonedToUtc(2026, 1, 15, 12, 'America/Los_Angeles'), at('2026-01-15T20:00:00Z'))
    assert.equal(zonedToUtc(2026, 3, 8, 3.5, 'America/Los_Angeles'), at('2026-03-08T10:30:00Z'))
    assert.equal(zonedToUtc(2026, 7, 1, 19.75, 'America/Los_Angeles'), at('2026-07-02T02:45:00Z'))
    assert.equal(zonedToUtc(2026, 6, 1, 12, 'Asia/Singapore'), at('2026-06-01T04:00:00Z'))
  })

  test('takes a time that the clocks skip in spring as the hour before', () => {
    assert.equal(zonedToUtc(2026, 3, 8, 2.5, 'America/Los_Angeles'), at('2026-03-08T09:30:00Z'))
  })

  test('reads an instant back as the same local time', () => {
    for (const [tz, h] of [['Asia/Tokyo', 5.45], ['America/Los_Angeles', 23.5], ['Asia/Singapore', 0]]) {
      const w = wallClock(zonedToUtc(2026, 4, 14, h, tz), tz)
      assert.deepEqual([w.y, w.mo, w.d], [2026, 4, 14], tz)
      assert.ok(Math.abs(w.h - h) < 1 / 3600, `${tz} ${w.h}`)
    }
  })
})

describe('the clock a scene follows', () => {
  const place = { lat: 1.29, lon: 103.87, tz: 'Asia/Singapore' }

  test('gives the local hour, the fraction of the year and the sun', () => {
    const c = clockAt(place, zonedToUtc(2026, 7, 2, 18.5, place.tz))
    assert.ok(Math.abs(c.hour - 18.5) < 1e-6)
    // Day 183 at 6.30 pm: the year moves on through the day, not in a step at midnight.
    assert.ok(Math.abs(c.year - (182 + 18.5 / 24) / 365) < 1e-6, `${c.year}`)
    assert.deepEqual(c.sun, sunPosition(zonedToUtc(2026, 7, 2, 18.5, place.tz), place.lat, place.lon))
  })

  test('starts the year at zero at local midnight on 1 January and stays below one through a leap year', () => {
    assert.equal(clockAt(place, zonedToUtc(2026, 1, 1, 0, place.tz)).year, 0)
    assert.ok(clockAt(place, zonedToUtc(2028, 12, 31, 23.9, place.tz)).year < 1)
  })

  test('finds a scene\'s still moment, a day of the year at a local hour, in a given year', () => {
    assert.equal(momentOf(place, 2026, 80, 19.55), zonedToUtc(2026, 3, 21, 19.55, place.tz))
    assert.equal(momentOf(place, 2028, 80, 19.55), zonedToUtc(2028, 3, 20, 19.55, place.tz))
    const la = { lat: 37.83, lon: -122.48, tz: 'America/Los_Angeles' }
    assert.equal(momentOf(la, 2026, 196, 20.25), zonedToUtc(2026, 7, 15, 20.25, la.tz))
    assert.equal(momentOf(place, 2026, 366, 12), zonedToUtc(2027, 1, 1, 12, place.tz))
  })

  test('shows now, held still, for a scene without a moment of its own', () => {
    const now = zonedToUtc(2027, 8, 9, 10, place.tz)
    assert.deepEqual(clockFor({ place }, now, true), clockAt(place, now))
  })

  test('shows the scene\'s own moment of this year when still, and now otherwise', () => {
    const time = { place, still: { day: 80, hour: 19.55, t: 40 } }
    const now = zonedToUtc(2027, 8, 9, 10, place.tz)
    assert.deepEqual(clockFor(time, now, false), clockAt(place, now))
    assert.deepEqual(clockFor(time, now, true), clockAt(place, zonedToUtc(2027, 3, 21, 19.55, place.tz)))
  })
})
