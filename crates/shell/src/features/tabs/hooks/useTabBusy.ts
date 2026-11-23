import { useEffect, useState } from 'react'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

import { commands } from '@/bindings/commands'
import type { TabId } from '@/bindings/types'

/** Snapshot broadcast whenever the set of busy tabs changes. */
const TAB_BUSY_EVENT = 'wis-tab-busy'

/** Tabs doing work in the background (`tabs/busy.rs`), which sleep spares. */
export function useTabBusy(): ReadonlySet<TabId> {
  const [busy, setBusy] = useState<ReadonlySet<TabId>>(new Set())

  useEffect(() => {
    let cancelled = false
    let heard = false
    let unlisten: UnlistenFn | null = null
    const apply = (ids: TabId[]) => setBusy(new Set(ids))

    void listen<TabId[]>(TAB_BUSY_EVENT, (e) => {
      heard = true
      apply(e.payload)
    })
      .then((fn) => {
        if (cancelled) fn()
        else unlisten = fn
        return cancelled ? null : commands.tabBusyState()
      })
      .then((ids) => {
        if (ids && !cancelled && !heard) apply(ids)
      })
      .catch(() => undefined)

    return () => {
      cancelled = true
      unlisten?.()
    }
  }, [])

  return busy
}
