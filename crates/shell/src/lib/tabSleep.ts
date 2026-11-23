/** Whether a hidden background tab's webview sleeps now. */

export interface HiddenTab {
  /** Playing audio or floating as a mini player: kept, its delay running on. */
  spared: boolean
  /** Doing work: kept, its delay starting again. */
  busy: boolean
  forced: boolean
  /** When its delay started, or null before it was first seen hidden. */
  since: number | null
}

export type SleepVerdict = 'sleep' | 'start' | 'wait'

export function sleepVerdict(tab: HiddenTab, now: number, delay: number): SleepVerdict {
  if (tab.spared) return 'wait'
  if (tab.busy) return 'start'
  if (tab.forced) return 'sleep'
  if (tab.since === null) return 'start'
  return now - tab.since < delay ? 'wait' : 'sleep'
}
