/**
 * The scenes the launchpad can draw. Mirrors `SCENES` in the Rust core's
 * `appearance/background.rs`. Each scene's shader loads only when shown.
 */

import type { SceneSource } from '@/features/scenes/lib/renderer'

export interface SceneEntry {
  id: string
  name: string
  /** CSS under the scene, and in its place until the first frame or without WebGL. */
  backdrop: string
  load: () => Promise<SceneSource>
}

export const SCENE_LIST: readonly SceneEntry[] = [
  {
    id: 'aurora',
    name: 'Aurora over water',
    backdrop: 'linear-gradient(180deg, #050a18 0%, #0c1a32 61%, #02040a 62%, #0f1b30 63%, #1a2840 100%)',
    load: () => import('@/features/scenes/scenes/aurora').then((m) => m.AURORA),
  },
]

export function sceneById(id: string): SceneEntry | null {
  return SCENE_LIST.find((s) => s.id === id) ?? null
}
