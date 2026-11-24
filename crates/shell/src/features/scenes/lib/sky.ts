/**
 * The clock a scene follows: the sun's position for a place and moment, and wall-clock time in
 * the place's own zone.
 */

export interface Place {
  lat: number
  lon: number
  /** IANA zone. */
  tz: string
}

export interface SceneClock {
  /** Local hour at the place, 0 to 24. */
  hour: number
  /** How far through the year, 0 at local midnight on 1 January. */
  year: number
  /** Altitude (negative below the horizon) and azimuth from north, clockwise, in radians. */
  sun: [number, number]
}

/** A scene that follows the clock at a place, and the moment it shows under Reduce Motion: without one, now. */
export interface SceneTime {
  place: Place
  /** Day of the year (1 to 365), local hour, animation time, and choices for the options left unset. */
  still?: { day: number; hour: number; t: number; options?: Readonly<Record<string, string>> }
}

export interface WallTime {
  y: number
  mo: number
  d: number
  /** Hour with minutes and seconds as a fraction. */
  h: number
}

const DEG = Math.PI / 180
const DAY_MS = 86_400_000
/** Days from the Unix epoch to the J2000 epoch. */
const J2000 = 10_957.5

/** Local sidereal time in radians. */
export function siderealTime(ms: number, lon: number): number {
  const n = ms / DAY_MS - J2000
  const gmst = (((18.697374558 + 24.06570982441908 * n) % 24) + 24) % 24
  return (gmst * 15 + lon) * DEG
}

export function sunPosition(ms: number, lat: number, lon: number): [number, number] {
  const n = ms / DAY_MS - J2000
  const mean = (280.46 + 0.9856474 * n) % 360
  const anomaly = ((((357.528 + 0.9856003 * n) % 360) + 360) % 360) * DEG
  const lambda = (mean + 1.915 * Math.sin(anomaly) + 0.02 * Math.sin(2 * anomaly)) * DEG
  const tilt = (23.439 - 0.0000004 * n) * DEG
  const ra = Math.atan2(Math.cos(tilt) * Math.sin(lambda), Math.cos(lambda))
  const dec = Math.asin(Math.sin(tilt) * Math.sin(lambda))
  const hourAngle = siderealTime(ms, lon) - ra
  const phi = lat * DEG
  const alt = Math.asin(Math.sin(phi) * Math.sin(dec) + Math.cos(phi) * Math.cos(dec) * Math.cos(hourAngle))
  const az = Math.atan2(-Math.sin(hourAngle), Math.cos(phi) * Math.tan(dec) - Math.sin(phi) * Math.cos(hourAngle))
  return [alt, (az + 2 * Math.PI) % (2 * Math.PI)]
}

const formats = new Map<string, Intl.DateTimeFormat>()
function format(tz: string): Intl.DateTimeFormat {
  let f = formats.get(tz)
  if (!f) {
    f = new Intl.DateTimeFormat('en-GB', {
      timeZone: tz, hourCycle: 'h23', year: 'numeric', month: 'numeric', day: 'numeric',
      hour: 'numeric', minute: 'numeric', second: 'numeric',
    })
    formats.set(tz, f)
  }
  return f
}

export function wallClock(ms: number, tz: string): WallTime {
  const p: Record<string, number> = {}
  for (const part of format(tz).formatToParts(ms)) if (part.type !== 'literal') p[part.type] = Number(part.value)
  return { y: p.year, mo: p.month, d: p.day, h: p.hour + p.minute / 60 + (p.second + (ms % 1000) / 1000) / 60 / 60 }
}

/**
 * The instant of local time `h` (fractional hours) on y-mo-d in `tz`. A time the clocks skip in spring gives
 * the hour before.
 */
export function zonedToUtc(y: number, mo: number, d: number, h: number, tz: string): number {
  const naive = Date.UTC(y, mo - 1, d) + Math.round(h * 3_600_000)
  const offset = (ms: number) => {
    const w = wallClock(ms, tz)
    return Date.UTC(w.y, w.mo - 1, w.d) + Math.round(w.h * 3_600_000) - ms
  }
  const first = naive - offset(naive)
  return naive - offset(first)
}

export function clockAt(place: Place, ms: number): SceneClock {
  const w = wallClock(ms, place.tz)
  const day = (Date.UTC(w.y, w.mo - 1, w.d) - Date.UTC(w.y, 0, 1)) / DAY_MS
  const days = (Date.UTC(w.y + 1, 0, 1) - Date.UTC(w.y, 0, 1)) / DAY_MS
  return { hour: w.h, year: (day + w.h / 24) / days, sun: sunPosition(ms, place.lat, place.lon) }
}

/** The instant of local hour `hour` on day `day` of `year` at the place; day 366 of a short year is 1 January. */
export function momentOf(place: Place, year: number, day: number, hour: number): number {
  const date = new Date(Date.UTC(year, 0, day))
  return zonedToUtc(date.getUTCFullYear(), date.getUTCMonth() + 1, date.getUTCDate(), hour, place.tz)
}

/** The clock a timed scene shows at `ms`. */
export function clockFor(time: SceneTime, ms: number, still: boolean): SceneClock {
  if (!still || !time.still) return clockAt(time.place, ms)
  const year = wallClock(ms, time.place.tz).y
  return clockAt(time.place, momentOf(time.place, year, time.still.day, time.still.hour))
}
