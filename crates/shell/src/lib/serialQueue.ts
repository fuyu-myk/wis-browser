/**
 * Runs async calls one at a time, in the order they were made. A failed
 * call only rejects for its caller.
 */
export function serialQueue(): <T>(op: () => Promise<T>) => Promise<T> {
  let tail: Promise<unknown> = Promise.resolve()
  return <T>(op: () => Promise<T>): Promise<T> => {
    const next = tail.then(op)
    tail = next.catch(() => undefined)
    return next
  }
}
