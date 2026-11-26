import { useEffect, useMemo } from 'react'
import { listen } from '@tauri-apps/api/event'
import { useQuery, useQueryClient, type QueryClient } from '@tanstack/react-query'

import { commands } from '@/bindings/commands'
import type { SceneFileInfo } from '@/bindings/types'
import { sceneById, type SceneEntry } from '@/features/scenes/lib/catalogue'
import { dropInEntry, isDropSceneId } from '@/features/scenes/lib/dropins'

export const SCENE_FILES_KEY = ['scene-files'] as const
/** Sent by the shell to every window when a scene file is added or removed. */
const CHANGED = 'scene-files-changed'
const NONE: readonly SceneFileInfo[] = []

let watching = false

function watch(qc: QueryClient): void {
  if (watching) return
  watching = true
  listen<void>(CHANGED, () => void qc.invalidateQueries({ queryKey: SCENE_FILES_KEY })).catch((err: unknown) => {
    watching = false
    // eslint-disable-next-line no-console
    console.warn('scene files', err)
  })
}

/** The drop-in scene files kept, by name; read only when `enabled`. */
export function useSceneFiles(enabled = true): readonly SceneFileInfo[] {
  const qc = useQueryClient()
  useEffect(() => watch(qc), [qc])
  const { data } = useQuery({
    queryKey: SCENE_FILES_KEY,
    queryFn: () => commands.listSceneFiles(),
    staleTime: Infinity,
    enabled,
  })
  return data ?? NONE
}

/** A built-in scene, or a drop-in in the library; null for neither. A replaced file gives a new entry. */
export function useSceneEntry(id: string): SceneEntry | null {
  const drop = isDropSceneId(id)
  const files = useSceneFiles(drop)
  const file = drop ? files.find((f) => f.id === id) : undefined
  const name = file?.name, kind = file?.kind, version = file?.version
  return useMemo(
    () => sceneById(id) ?? (name && kind && version ? dropInEntry({ id, name, kind, version }) : null),
    [id, name, kind, version],
  )
}
