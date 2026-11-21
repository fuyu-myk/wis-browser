/** Checks on a canvas agent tool call's arguments, and the error a bad one answers with. */

/** A call the model got wrong: the message goes back to it, the summary to the user. */
export class ToolError extends Error {
  readonly summary: string | undefined

  constructor(message: string, summary?: string) {
    super(message)
    this.summary = summary
  }
}

export const fail = (message: string, summary?: string): never => {
  throw new ToolError(message, summary)
}

export const finite = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v)

export const strings = (v: unknown): string[] | null =>
  Array.isArray(v) && v.every((s) => typeof s === 'string') ? v : null

export const records = (v: unknown): Record<string, unknown>[] | null =>
  Array.isArray(v) && v.every((r) => typeof r === 'object' && r !== null && !Array.isArray(r))
    ? (v as Record<string, unknown>[])
    : null

/** How much slide text, notes and table rows one read hands back, across every card in it. */
const READ_CHARS = 30_000

/** What is left of a read's characters. */
export interface Room {
  left: number
}

export const readRoom = (): Room => ({ left: READ_CHARS })
