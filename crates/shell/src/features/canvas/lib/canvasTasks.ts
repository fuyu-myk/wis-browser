/** Checklists in notes: ticking a task, and Enter on a task line starting the next. */

/** Indent, marker (a bullet, or a number and its `.` or `)`), and box. */
const TASK_LINE = /^(\s*)(?:([-*+])|(\d{1,3})([.)]))\s+\[([ xX])\](?:\s+|$)/

/** Whether `before` ends inside a code block, its fences read as the Markdown parser reads them. */
function inCode(before: string): boolean {
  let open = false
  for (const line of before.split('\n')) {
    if (open ? /^```\s*$/.test(line) : /^```[A-Za-z0-9+#._-]*\s*$/.test(line)) open = !open
  }
  return open
}

/** Replace `from` to `to` of the text with `insert`. */
export interface Edit {
  from: number
  to: number
  insert: string
}

/** The text with the task on `line` ticked or cleared; unchanged when that line holds no task. */
export function toggleTask(text: string, line: number): string {
  const lines = text.split('\n')
  const task = TASK_LINE.exec(lines[line] ?? '')
  if (!task) return text
  const box = task[0].indexOf('[') + 1
  const own = lines[line]
  lines[line] = own.slice(0, box) + (task[5] === ' ' ? 'x' : ' ') + own.slice(box + 1)
  return lines.join('\n')
}

/**
 * Enter at `caret`: past a task's box, a new unticked task below; on an empty
 * task, the box goes and the list ends. Null leaves Enter a plain new line.
 */
export function continueTask(text: string, caret: number): Edit | null {
  const start = text.lastIndexOf('\n', caret - 1) + 1
  const next = text.indexOf('\n', caret)
  const end = next === -1 ? text.length : next
  const line = text.slice(start, end)
  const task = TASK_LINE.exec(line)
  if (!task || caret - start < task[0].length || inCode(text.slice(0, start))) return null
  if (line.slice(task[0].length).trim() === '') return { from: start, to: end, insert: '' }
  const [, indent, bullet, number, dot] = task
  const marker = bullet ?? `${Number(number) + 1}${dot}`
  return { from: caret, to: caret, insert: `\n${indent}${marker} [ ] ` }
}
