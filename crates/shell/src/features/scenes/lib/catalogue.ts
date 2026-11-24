/**
 * The scenes the launchpad can draw. Mirrors `SCENES` in the Rust core's
 * `appearance/background.rs`. Each scene's shader loads only when shown.
 */

import type { SceneSource } from '@/features/scenes/lib/renderer'
import type { SceneTime } from '@/features/scenes/lib/sky'

export interface SceneEntry {
  id: string
  name: string
  /** CSS under the scene, and in its place until the first frame or without WebGL. */
  backdrop: string
  time?: SceneTime
  load: () => Promise<SceneSource>
}

export const SCENE_LIST: readonly SceneEntry[] = [
  {
    id: 'aurora',
    name: 'Aurora over water',
    backdrop: 'linear-gradient(180deg, #050a18 0%, #0c1a32 61%, #02040a 62%, #0f1b30 63%, #1a2840 100%)',
    load: () => import('@/features/scenes/scenes/aurora').then((m) => m.AURORA),
  },
  {
    id: 'marina-bay',
    name: 'Marina Bay',
    backdrop: 'linear-gradient(180deg, #2b3463 0%, #7a5a85 42%, #df8e68 70%, #1b2033 73%, #3a3550 100%)',
    time: { place: { lat: 1.2895, lon: 103.8707, tz: 'Asia/Singapore' }, still: { day: 80, hour: 19.55, t: 40 } },
    load: () => import('@/features/scenes/scenes/marina-bay').then((m) => m.MARINA_BAY),
  },
]

export function sceneById(id: string): SceneEntry | null {
  return SCENE_LIST.find((s) => s.id === id) ?? null
}
