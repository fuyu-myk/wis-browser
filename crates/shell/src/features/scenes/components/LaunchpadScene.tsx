import { useEffect, useRef } from 'react'

import type { WorkspaceId } from '@/bindings/types'
import { useSceneEntry } from '@/features/scenes/hooks/useSceneFiles'
import { useSceneWeather } from '@/features/scenes/hooks/useSceneWeather'
import { optionValues } from '@/features/scenes/lib/catalogue'
import { startScene, type SceneHandle } from '@/features/scenes/lib/player'

interface LaunchpadSceneProps {
  sceneId: string
  /** Percent. */
  dim: number
  /** The choices picked for the scene's options. */
  options?: Readonly<Record<string, string>>
  /** Whose route a landmark's live weather is asked through. */
  workspaceId: WorkspaceId | null
}

/** Loaded on demand, so the renderer stays out of the main bundle until a scene is picked. */
export default function LaunchpadScene({ sceneId, dim, options, workspaceId }: LaunchpadSceneProps) {
  const layerRef = useRef<HTMLDivElement>(null)
  const handleRef = useRef<SceneHandle | null>(null)
  const dimRef = useRef(dim)
  dimRef.current = dim
  const entry = useSceneEntry(sceneId)
  const opts = entry
    ? { live: optionValues(entry, options, false), still: optionValues(entry, options, true) }
    : undefined
  const optsRef = useRef(opts)
  optsRef.current = opts
  const weather = useSceneWeather(sceneId, workspaceId, !!entry?.weather && options?.weather !== 'seasonal')
  const weatherRef = useRef(weather)
  weatherRef.current = weather

  useEffect(() => {
    const layer = layerRef.current
    if (!layer || !entry) return
    let cancelled = false
    entry
      .load()
      .then((scene) => {
        if (cancelled) return
        const host = layer.closest<HTMLElement>('.kb-content-host')
        handleRef.current = startScene({
          layer, host, scene, dim: dimRef.current / 100, time: entry.time ?? scene.time, opts: optsRef.current,
          onLost: entry.lost,
        })
        handleRef.current.setWeather(weatherRef.current)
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
  }, [entry])

  useEffect(() => {
    handleRef.current?.setDim(dim / 100)
  }, [dim])

  useEffect(() => {
    handleRef.current?.setWeather(weather)
  }, [weather])

  useEffect(() => {
    if (opts) handleRef.current?.setOpts(opts)
  })

  return <div ref={layerRef} className="kb-scene" aria-hidden="true" />
}
