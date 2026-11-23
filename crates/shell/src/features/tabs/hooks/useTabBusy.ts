import { useEffect, useState } from 'react'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

import { commands } from '@/bindings/commands'
import type { TabId } from '@/bindings/types'

/** Snapshot broadcast whenever the set of busy tabs changes. */
const TAB_BUSY_EVENT = 'wis-tab-busy'

/** `seq` counts the changes; snapshots sent from different threads can arrive out of order. */
interface BusySnapshot {
  seq: number
  ids: TabId[]
}

/** Tabs doing work in the background (`tabs/busy.rs`), which sleep spares. */
export function useTabBusy(): ReadonlySet<TabId> {
  const [busy, setBusy] = useState<ReadonlySet<TabId>>(new Set())

  useEffect(() => {
    let cancelled = false
    let newest = -1
    let unlisten: UnlistenFn | null = null
    const apply = ({ seq, ids }: BusySnapshot) => {
      if (cancelled || seq <= newest) return
      newest = seq
      setBusy(new Set(ids))
    }

    void listen<BusySnapshot>(TAB_BUSY_EVENT, (e) => apply(e.payload))
      .then((fn) => {
        if (cancelled) fn()
        else unlisten = fn
        return cancelled ? null : commands.tabBusyState()
      })
      .then((snapshot) => {
        if (snapshot) apply(snapshot)
      })
      .catch(() => undefined)

    return () => {
      cancelled = true
      unlisten?.()
    }
  }, [])

  return busy
}
