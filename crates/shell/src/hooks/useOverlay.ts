/**
 * Frontend handle on a named overlay webview. The first call to
 * `show(rect)` lazily creates the webview via `ensureOverlay`; subsequent
 * calls just reposition it. `hide` collapses it via `hideOverlay`. Calls land
 * in the order they are made.
 *
 * `show` accepts a `DOMRect`-like object so callers can pass any anchor's
 * `getBoundingClientRect()` straight through.
 *
 * The returned object is stable for a given name, so it is safe as an effect
 * dependency: an effect that re-ran on every render would re-subscribe its
 * Tauri listeners each time and could drop events in the gap.
 */

import { useCallback, useMemo, useRef } from 'react'

import { commands } from '@/bindings/commands'
import { serialQueue } from '@/lib/serialQueue'

interface Rect {
  x: number
  y: number
  width: number
  height: number
}

interface UseOverlayReturn {
  show: (rect: Rect) => Promise<void>
  hide: () => Promise<void>
}

export function useOverlay(name: string): UseOverlayReturn {
  const ensuredRef = useRef(false)
  const runRef = useRef<ReturnType<typeof serialQueue> | null>(null)
  runRef.current ??= serialQueue()
  const run = runRef.current

  const show = useCallback(
    (rect: Rect) =>
      run(async () => {
        if (!ensuredRef.current) {
          await commands.ensureOverlay(name)
          ensuredRef.current = true
        }
        await commands.setOverlayBounds(name, rect.x, rect.y, rect.width, rect.height)
      }),
    [name, run],
  )

  const hide = useCallback(
    () =>
      run(async () => {
        if (!ensuredRef.current) return
        await commands.hideOverlay(name)
      }),
    [name, run],
  )

  return useMemo(() => ({ show, hide }), [show, hide])
}
