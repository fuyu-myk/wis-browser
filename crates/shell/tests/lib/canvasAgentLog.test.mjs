// A canvas's agent history as it is kept (`features/canvas/lib/canvasAgentLog.ts`).

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { describe, test } from 'node:test'

import * as kept from '../../src/features/canvas/lib/canvasAgentLog.ts'

let id = 0
const user = (text, at) => ({ id: ++id, kind: 'user', text, files: [], ...(at === undefined ? {} : { at }) })
const reply = (text) => ({ id: ++id, kind: 'reply', text })
const think = (text, ms) => ({ id: ++id, kind: 'think', text, ms, live: false })
const step = (text, details = []) => ({ id: ++id, kind: 'step', text, details })
const remembered = [
  { role: 'user', content: 'Make a plan' },
  { role: 'assistant', content: 'Done.' },
]

describe('what a canvas keeps', () => {
  test('prompts, replies and steps, and thinking only as how long it took', () => {
    const log = [user('Make a plan', 5), think('Long reasoning', 4000), step('Made 3 cards', ['A', 'B']), reply('Here')]
    const back = kept.readKeptLog(kept.writeKeptLog(log, remembered))
    assert.deepEqual(back.entries, [
      { kind: 'user', text: 'Make a plan', files: [], at: 5 },
      { kind: 'think', text: '', ms: 4000, live: false },
      { kind: 'step', text: 'Made 3 cards', details: ['A', 'B'] },
      { kind: 'reply', text: 'Here' },
    ])
    assert.deepEqual(back.history, remembered)
  })

  test('a thought still under way is not kept', () => {
    const log = [user('Hi'), { id: ++id, kind: 'think', text: 'Half a thought', ms: null, live: true }]
    assert.deepEqual(kept.readKeptLog(kept.writeKeptLog(log, [])).entries, [{ kind: 'user', text: 'Hi', files: [] }])
  })

  test('nothing when the log is empty', () => {
    assert.equal(kept.writeKeptLog([], remembered), null)
  })

  test('only the last 100 prompts and what followed them', () => {
    const log = Array.from({ length: 120 }, (_, i) => [user(`p${i}`), reply(`r${i}`)]).flat()
    const back = kept.readKeptLog(kept.writeKeptLog(log, []))
    const prompts = back.entries.filter((e) => e.kind === 'user')
    assert.equal(prompts.length, 100)
    assert.equal(prompts[0].text, 'p20')
    assert.equal(back.entries[0].kind, 'user')
  })

  test('the oldest prompts give way to stay within the size limit', () => {
    const big = 'x'.repeat(19_000)
    const log = Array.from({ length: 100 }, () => [user(big), reply(big)]).flat()
    const text = kept.writeKeptLog(log, remembered)
    assert.ok(new TextEncoder().encode(text).length <= kept.MAX_AGENT_LOG_BYTES)
    const back = kept.readKeptLog(text)
    assert.ok(back.entries.length > 0 && back.entries[0].kind === 'user')
    assert.deepEqual(back.history, remembered)
  })

  test('a newest prompt too big for the limit is kept without its steps', () => {
    const details = Array.from({ length: 100 }, () => 'd'.repeat(1000))
    const log = [user('Big turn'), ...Array.from({ length: 40 }, () => step('Did', details)), reply('Done')]
    const text = kept.writeKeptLog(log, remembered)
    assert.ok(new TextEncoder().encode(text).length <= kept.MAX_AGENT_LOG_BYTES)
    assert.deepEqual(
      kept.readKeptLog(text).entries.map((e) => e.kind),
      ['user', 'reply'],
    )
  })

  test('what the agent remembers stays within its share, oldest first out', () => {
    const long = Array.from({ length: 40 }, (_, i) => ({ role: i % 2 ? 'assistant' : 'user', content: '\u0001'.repeat(20_000) }))
    const text = kept.writeKeptLog([user('Hi'), reply('Hello')], long)
    assert.ok(new TextEncoder().encode(text).length <= kept.MAX_AGENT_LOG_BYTES)
    const back = kept.readKeptLog(text)
    assert.ok(back.history.length > 0 && back.history.length < long.length)
    assert.equal(back.history[0].role, 'user')
    assert.equal(back.entries.length, 2)
  })

  test('the limit matches what Rust takes', () => {
    const rust = readFileSync(new URL('../../src-tauri/src/canvas/store.rs', import.meta.url), 'utf8')
    assert.match(rust, /pub const MAX_AGENT_LOG_BYTES: usize = 2 \* 1024 \* 1024;/)
    assert.equal(kept.MAX_AGENT_LOG_BYTES, 2 * 1024 * 1024)
  })
})

describe('reading what was kept', () => {
  test('anything unreadable is an empty history', () => {
    for (const raw of [null, '', 'not json', '{"entries":[]}', '[]']) {
      assert.deepEqual(kept.readKeptLog(raw), { entries: [], history: [] })
    }
  })

  test('a history from a newer Wis is left alone', () => {
    assert.equal(kept.readKeptLog('{"version":2,"entries":[]}'), null)
  })

  test('numbers that are not times or durations are dropped', () => {
    const raw = '{"version":1,"entries":[{"kind":"user","text":"a","files":[],"at":1e999},{"kind":"think","ms":-5}],"history":[]}'
    assert.deepEqual(kept.readKeptLog(raw).entries, [
      { kind: 'user', text: 'a', files: [] },
      { kind: 'think', text: '', ms: null, live: false },
    ])
  })

  test('what the agent remembers starts with a prompt', () => {
    const raw = JSON.stringify({ version: 1, entries: [], history: [{ role: 'assistant', content: 'x' }, ...remembered] })
    assert.deepEqual(kept.readKeptLog(raw).history, remembered)
  })

  test('drops what it does not know and keeps the rest', () => {
    const raw = JSON.stringify({
      version: 1,
      entries: [
        { kind: 'user', text: 'Hi', files: ['a.pdf', 7], at: 'soon' },
        { kind: 'html', text: '<b>' },
        { kind: 'reply', text: 5 },
        { kind: 'error', text: 'Failed' },
      ],
      history: [{ role: 'system', content: 'x' }, { role: 'user', content: 'Hi' }, { role: 'assistant' }],
    })
    assert.deepEqual(kept.readKeptLog(raw), {
      entries: [
        { kind: 'user', text: 'Hi', files: ['a.pdf'] },
        { kind: 'error', text: 'Failed' },
      ],
      history: [{ role: 'user', content: 'Hi' }],
    })
  })
})

describe('sessions in the log', () => {
  const now = new Date(2026, 10, 15, 16, 30).getTime()
  const at = (day, hour, minute = 0) => new Date(2026, 10, day, hour, minute).getTime()

  test('each session is headed once the log holds more than one', () => {
    const log = [user('a', at(14, 9)), reply('x'), user('b', at(14, 9, 10)), user('c', at(15, 16)), user('d')]
    const labels = kept.sessionLabels(log, now)
    assert.deepEqual([...labels.keys()], [log[0].id, log[3].id])
    assert.match(labels.get(log[0].id), /^Yesterday, /)
    assert.match(labels.get(log[3].id), /^Today, /)
  })

  test('one session today needs no heading', () => {
    assert.equal(kept.sessionLabels([user('a', at(15, 16)), user('b', at(15, 16, 5))], now).size, 0)
  })

  test('one session from an earlier day is headed with its date', () => {
    const log = [user('a', at(3, 10))]
    assert.deepEqual([...kept.sessionLabels(log, now).keys()], [log[0].id])
  })

  test('older days carry their date', () => {
    const label = kept.whenLabel(at(3, 10, 5), now)
    assert.match(label, /3/)
    assert.doesNotMatch(label, /Today|Yesterday/)
  })
})
