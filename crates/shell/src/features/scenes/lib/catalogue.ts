/**
 * The scenes the launchpad can draw. Mirrors `SCENES` in the Rust core's
 * `appearance/background.rs`. Each scene's shader loads only when shown.
 */

import type { SceneSource } from '@/features/scenes/lib/renderer'
import type { SceneTime } from '@/features/scenes/lib/sky'

export interface SceneChoice {
  id: string
  label: string
  /** What the shader reads for this choice. */
  value: number
}

export interface SceneOption {
  id: string
  label: string
  /** Which of the shader's four option values, `uOpts` x to w, it sets; none for one the page reads itself. */
  slot?: number
  /** The first is the default. */
  choices: readonly SceneChoice[]
}

export interface SceneEntry {
  id: string
  name: string
  /** CSS under the scene, and in its place until the first frame or without WebGL. */
  backdrop: string
  time?: SceneTime
  /** Follows live weather at its place, unless its Weather option is Seasonal. */
  weather?: boolean
  options?: readonly SceneOption[]
  load: () => Promise<SceneSource>
  /** Drawing it lost the GPU; a drop-in is then skipped until its file changes. */
  lost?: () => void
}

type Choice = [id: string, label: string, value: number]

const AUTO: Choice = ['auto', 'Auto', 0]
const LATER_SEASONS: Choice[] = [['summer', 'Summer', 0.5], ['autumn', 'Autumn', 0.75], ['winter', 'Winter', 1]]

function option(id: string, label: string, slot: number | undefined, ...list: Choice[]): SceneOption {
  return { id, label, slot, choices: list.map(([choice, name, value]) => ({ id: choice, label: name, value })) }
}

/** Live weather, asked for while the scene shows, or the scene's own seasons. */
const WEATHER = option('weather', 'Weather', undefined, ['live', 'Live', 0], ['seasonal', 'Seasonal', 1])

export const SCENE_LIST: readonly SceneEntry[] = [
  {
    id: 'aurora',
    name: 'Aurora over water',
    backdrop: 'linear-gradient(180deg, #050a18 0%, #0c1a32 61%, #02040a 62%, #0f1b30 63%, #1a2840 100%)',
    load: () => import('@/features/scenes/scenes/aurora').then((m) => m.AURORA),
  },
  {
    id: 'night-sky',
    name: 'Night sky',
    backdrop: 'linear-gradient(180deg, #0a0d17 0%, #2b2531 13%, #171b2a 28%, #0e1424 55%, #161e30 77%, #05070b 80%)',
    options: [
      option('facing', 'Facing', 0, AUTO, ['north', 'North', 0.25], ['east', 'East', 0.5], ['south', 'South', 0.75],
        ['west', 'West', 1]),
      option('figures', 'Constellations', 1, ['off', 'Off', 0], ['on', 'On', 1]),
    ],
    load: () => import('@/features/scenes/scenes/night-sky').then((m) => m.NIGHT_SKY),
  },
  {
    id: 'marina-bay',
    name: 'Marina Bay',
    backdrop: 'linear-gradient(180deg, #2b3463 0%, #7a5a85 42%, #df8e68 70%, #1b2033 73%, #3a3550 100%)',
    time: { place: { lat: 1.2895, lon: 103.8707, tz: 'Asia/Singapore' }, still: { day: 80, hour: 19.55, t: 40 } },
    weather: true,
    options: [
      WEATHER,
      option('clouds', 'Clouds', 0, AUTO, ['few', 'Few', 0.2], ['some', 'Some', 0.55], ['many', 'Many', 1]),
      option('light-show', 'Light show', 1, ['on', '8 and 9 pm', 0], ['off', 'Off', 1]),
    ],
    load: () => import('@/features/scenes/scenes/marina-bay').then((m) => m.MARINA_BAY),
  },
  {
    id: 'golden-gate',
    name: 'Golden Gate',
    backdrop: 'linear-gradient(180deg, #25366f 0%, #5f5881 36%, #b27b90 48%, #875850 55%, #b5868b 66%, #a48185 100%)',
    time: {
      place: { lat: 37.8297, lon: -122.4836, tz: 'America/Los_Angeles' },
      still: { day: 196, hour: 20.25, t: 40, options: { fog: 'thick' } },
    },
    weather: true,
    options: [
      WEATHER,
      option('fog', 'Fog', 0, AUTO, ['none', 'None', 0.25], ['light', 'Light', 0.6], ['thick', 'Thick', 1]),
    ],
    load: () => import('@/features/scenes/scenes/golden-gate').then((m) => m.GOLDEN_GATE),
  },
  {
    id: 'yosemite',
    name: 'Yosemite',
    backdrop: 'linear-gradient(180deg, #273368 0%, #2e386a 20%, #8f6c71 40%, #735046 60%, #282729 72%, #0d130d 88%)',
    time: {
      place: { lat: 37.7156, lon: -119.6774, tz: 'America/Los_Angeles' },
      still: { day: 145, hour: 19.72, t: 12 },
    },
    weather: true,
    options: [
      WEATHER,
      option('season', 'Season', 0, AUTO, ['spring', 'Spring', 0.25], ...LATER_SEASONS),
      option('falls', 'Waterfall', 1, AUTO, ['wisp', 'Wisp', 0.33], ['full', 'Full', 0.67], ['frozen', 'Frozen', 1]),
      option('mist', 'Valley mist', 2, AUTO, ['none', 'None', 0.5], ['always', 'Always', 1]),
      option('headlamps', 'Headlamps', 3, AUTO, ['off', 'Off', 1]),
    ],
    load: () => import('@/features/scenes/scenes/yosemite').then((m) => m.YOSEMITE),
  },
  {
    id: 'fuji',
    name: 'Mt Fuji',
    backdrop: 'linear-gradient(180deg, #162d5b 0%, #3e4261 24%, #3f3240 40%, #2e2e35 64%, #77454c 72%, #7c4148 100%)',
    time: { place: { lat: 35.5011, lon: 138.8013, tz: 'Asia/Tokyo' }, still: { day: 104, hour: 5.45, t: 40 } },
    weather: true,
    options: [
      WEATHER,
      option('season', 'Season', 0, AUTO, ['blossom', 'Blossom', 0.25], ...LATER_SEASONS),
      option('clouds', 'Clouds', 1, AUTO, ['some', 'Some', 0.33], ['none', 'None', 0.67], ['more', 'More', 1]),
      option('wind', 'Wind', 2, ['gentle', 'Gentle', 0], ['still', 'Still', 0.5], ['gusty', 'Gusty', 1]),
    ],
    load: () => import('@/features/scenes/scenes/fuji').then((m) => m.FUJI),
  },
]

export function sceneById(id: string): SceneEntry | null {
  return SCENE_LIST.find((s) => s.id === id) ?? null
}

/**
 * The four values a scene's options give its shader: each option's picked choice, else the still moment's when
 * `still`, else its first.
 */
export function optionValues(
  entry: SceneEntry,
  picked: Readonly<Record<string, string>> | undefined,
  still: boolean,
): number[] {
  const values = [0, 0, 0, 0]
  for (const option of entry.options ?? []) {
    if (option.slot === undefined) continue
    const find = (id: string | undefined) => option.choices.find((c) => c.id === id)
    const stillChoice = still ? find(entry.time?.still?.options?.[option.id]) : undefined
    values[option.slot] = (find(picked?.[option.id]) ?? stillChoice ?? option.choices[0]).value
  }
  return values
}
