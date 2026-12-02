/**
 * A debounced edit, held with the workspace it was made in so it is sent
 * there even if the editor has moved on.
 */
export interface PendingApply<Id, T> {
  schedule(id: Id, value: T): void
  /** Sends the edit now. */
  flush(): void
  /** Drops the edit. */
  cancel(): void
}

export function pendingApply<Id, T>(send: (id: Id, value: T) => void, delayMs: number): PendingApply<Id, T> {
  let timer: ReturnType<typeof setTimeout> | undefined
  let pending: { id: Id; value: T } | null = null

  const cancel = () => {
    clearTimeout(timer)
    timer = undefined
    pending = null
  }
  const flush = () => {
    const next = pending
    cancel()
    if (next) send(next.id, next.value)
  }

  return {
    schedule(id, value) {
      if (pending && pending.id !== id) flush()
      clearTimeout(timer)
      pending = { id, value }
      timer = setTimeout(flush, delayMs)
    },
    flush,
    cancel,
  }
}
