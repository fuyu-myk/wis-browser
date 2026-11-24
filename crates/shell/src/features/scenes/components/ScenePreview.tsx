import { useEffect, useRef } from 'react'

import { useSceneEntry } from '@/features/scenes/hooks/useSceneFiles'
import { optionValues } from '@/features/scenes/lib/catalogue'
import { startScene, type SceneHandle } from '@/features/scenes/lib/player'

interface ScenePreviewProps {
  sceneId: string
  /** Percent. */
  dim: number
  /** The choices picked for the scene's options. */
  options?: Readonly<Record<string, string>>
  /** CSS shown until the frame is drawn. */
  backdrop: string | undefined
}

/** One still frame of a scene, for the background editor. Loaded on demand with the renderer. */
export default function ScenePreview({ sceneId, dim, options, backdrop }: ScenePreviewProps) {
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

  useEffect(() => {
    const layer = layerRef.current
    if (!layer || !entry) return
    let cancelled = false
    entry
      .load()
      .then((scene) => {
        if (cancelled) return
        handleRef.current = startScene({
          layer, host: null, scene, dim: dimRef.current / 100, time: entry.time ?? scene.time, opts: optsRef.current,
          onLost: entry.lost,
          still: true,
        })
      })
      .catch((err: unknown) => {
        // eslint-disable-next-line no-console
        console.warn('scene preview', err)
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
    if (opts) handleRef.current?.setOpts(opts)
  })

  return (
    <div className="kb-ws-bg-preview is-scene" style={{ background: backdrop }} aria-hidden="true">
      <div ref={layerRef} className="kb-scene" />
    </div>
  )
}
