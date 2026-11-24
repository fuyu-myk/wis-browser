import { useEffect, useRef } from 'react'

import { sceneById } from '@/features/scenes/lib/catalogue'
import { startScene, type SceneHandle } from '@/features/scenes/lib/player'

interface ScenePreviewProps {
  sceneId: string
  /** Percent. */
  dim: number
  /** CSS shown until the frame is drawn. */
  backdrop: string | undefined
}

/** One still frame of a scene, for the background editor. Loaded on demand with the renderer. */
export default function ScenePreview({ sceneId, dim, backdrop }: ScenePreviewProps) {
  const layerRef = useRef<HTMLDivElement>(null)
  const handleRef = useRef<SceneHandle | null>(null)
  const dimRef = useRef(dim)
  dimRef.current = dim
  const entry = sceneById(sceneId)

  useEffect(() => {
    const layer = layerRef.current
    if (!layer || !entry) return
    let cancelled = false
    entry
      .load()
      .then((scene) => {
        if (cancelled) return
        handleRef.current = startScene({ layer, host: null, scene, dim: dimRef.current / 100, time: entry.time, still: true })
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

  return (
    <div className="kb-ws-bg-preview is-scene" style={{ background: backdrop }} aria-hidden="true">
      <div ref={layerRef} className="kb-scene" />
    </div>
  )
}
