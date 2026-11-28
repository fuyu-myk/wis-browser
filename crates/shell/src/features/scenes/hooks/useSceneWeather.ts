import { useEffect, useState } from 'react'

import { commands } from '@/bindings/commands'
import type { SceneWeather, WorkspaceId } from '@/bindings/types'
import { motionStill } from '@/lib/motion'

const EVERY_MS = 5 * 60 * 1000

/**
 * Live weather at a landmark scene's place while it is drawn live, asked through the workspace's route; null while
 * `live` is off, before the first answer, or when there is none to be had. Nothing is asked while the window is
 * hidden or the scene is still, as under Reduce Motion, since then no weather is drawn.
 */
export function useSceneWeather(scene: string, workspace: WorkspaceId | null, live: boolean): SceneWeather | null {
  const [weather, setWeather] = useState<SceneWeather | null>(null)

  useEffect(() => setWeather(null), [scene, live])

  useEffect(() => {
    if (!live || !workspace) return
    let gone = false
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)')
    const ask = () => {
      if (document.hidden || reduce.matches || motionStill()) return
      commands.sceneWeather(workspace, scene).then(
        (reading) => {
          if (!gone) setWeather(reading)
        },
        (err: unknown) => {
          // eslint-disable-next-line no-console
          console.warn('scene weather', err)
        },
      )
    }
    ask()
    const timer = window.setInterval(ask, EVERY_MS)
    document.addEventListener('visibilitychange', ask)
    reduce.addEventListener('change', ask)
    return () => {
      gone = true
      window.clearInterval(timer)
      document.removeEventListener('visibilitychange', ask)
      reduce.removeEventListener('change', ask)
    }
  }, [scene, workspace, live])

  return weather
}
