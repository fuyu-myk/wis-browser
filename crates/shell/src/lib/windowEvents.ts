/**
 * Events between one window's chrome and its overlays. Every window hears an
 * `emit`, so each payload names the window it was emitted in and listeners
 * drop the others.
 */

import { emit, listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'

/** A payload addressed to one window. */
export type InWindow<T extends object = object> = T & { window: string }

/** Emits `event` for this window's chrome and overlays only. */
export function emitInWindow<T extends object>(event: string, payload?: T): Promise<void> {
  return emit(event, { ...payload, window: getCurrentWindow().label })
}

/** Hears `event` only when it was emitted in this window. */
export function listenInWindow<T extends object = object>(
  event: string,
  handler: (payload: InWindow<T>) => void,
): Promise<UnlistenFn> {
  const own = getCurrentWindow().label
  return listen<InWindow<T> | null>(event, ({ payload }) => {
    if (payload?.window === own) handler(payload)
  })
}
