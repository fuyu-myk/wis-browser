/** The place a time zone stands for: its principal city, from the tz database. */

import { ZONES } from '@/features/scenes/data/zones'
import { wallClock, type Place } from '@/features/scenes/lib/sky'

/** The time zone's principal place, in degrees; elsewhere, such as UTC, the equator at the zone's offset. */
export function placeOf(tz: string, ms: number): { lat: number; lon: number } {
  if (Object.prototype.hasOwnProperty.call(ZONES, tz)) return { lat: ZONES[tz][0], lon: ZONES[tz][1] }
  let offset = 0
  try {
    const w = wallClock(ms, tz)
    offset = (Date.UTC(w.y, w.mo - 1, w.d) + w.h * 3_600_000 - ms) / 3_600_000
  } catch {
    // Not a zone at all: Greenwich.
  }
  return { lat: 0, lon: ((offset * 15 + 540) % 360) - 180 }
}

/** The place of this Mac's time zone. */
export function localPlace(): Place {
  const tz = new Intl.DateTimeFormat().resolvedOptions().timeZone
  return { ...placeOf(tz, Date.now()), tz }
}
