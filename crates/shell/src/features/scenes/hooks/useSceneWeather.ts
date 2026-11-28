import { useEffect, useState } from 'react'

import { commands } from '@/bindings/commands'
import type { SceneWeather, WorkspaceId } from '@/bindings/types'
import { motionStill } from '@/lib/motion'

const EVERY_MS = 5 * 60 * 1000
const DEV_KEY = 'wis.dev.scene-weather'

/** Dev builds only: a reading kept as JSON under `wis.dev.scene-weather` stands in for the service. */
function devWeather(): SceneWeather | null {
  try {
    const kept: unknown = JSON.parse(window.localStorage.getItem(DEV_KEY) ?? 'null')
    if (!kept || typeof kept !== 'object') return null
    const value = (key: keyof SceneWeather) => Number((kept as Record<string, unknown>)[key]) || 0
    const part = (key: keyof SceneWeather) => Math.min(Math.max(value(key), 0), 1)
    return { cloud: part('cloud'), fog: part('fog'), rain: part('rain'), snow: part('snow'), storm: part('storm') }
  } catch {
    return null
  }
}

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
      const dev = import.meta.env.DEV ? devWeather() : null
      if (dev) {
        setWeather(dev)
        return
      }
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
