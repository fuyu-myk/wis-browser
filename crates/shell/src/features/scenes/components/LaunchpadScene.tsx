import { useEffect, useRef } from 'react'

import { sceneById } from '@/features/scenes/lib/catalogue'
import { startScene, type SceneHandle } from '@/features/scenes/lib/player'

interface LaunchpadSceneProps {
  sceneId: string
  /** Percent. */
  dim: number
}

/** Loaded on demand, so the renderer stays out of the main bundle until a scene is picked. */
export default function LaunchpadScene({ sceneId, dim }: LaunchpadSceneProps) {
  const layerRef = useRef<HTMLDivElement>(null)
  const handleRef = useRef<SceneHandle | null>(null)
  const dimRef = useRef(dim)
  dimRef.current = dim

  useEffect(() => {
    const layer = layerRef.current, entry = sceneById(sceneId)
    if (!layer || !entry) return
    let cancelled = false
    entry
      .load()
      .then((scene) => {
        if (cancelled) return
        const host = layer.closest<HTMLElement>('.kb-content-host')
        handleRef.current = startScene({ layer, host, scene, dim: dimRef.current / 100, time: entry.time })
      })
      .catch((err: unknown) => {
        // eslint-disable-next-line no-console
        console.warn('launchpad scene', err)
      })
    return () => {
      cancelled = true
      handleRef.current?.stop()
      handleRef.current = null
    }
  }, [sceneId])

  useEffect(() => {
    handleRef.current?.setDim(dim / 100)
  }, [dim])

  return <div ref={layerRef} className="kb-scene" aria-hidden="true" />
}
