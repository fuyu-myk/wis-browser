// The clear-data dialog's time ranges and site-data slices (`features/privacy/lib/clearData.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import {
  ALL_SITE_DATA_KINDS,
  CLEAR_RANGES,
  SITE_DATA_KIND_ROWS,
  clearSince,
  siteDataNote,
  siteDataTargets,
} from '../../src/features/privacy/lib/clearData.ts'
import { readSource } from '../support/l3-harness.mjs'

const NOW_MS = 1_790_000_000_750

describe('how far back a clear reaches', () => {
  test('each range reaches back its span from the current unix second', () => {
    const now = Math.floor(NOW_MS / 1000)
    assert.equal(clearSince('hour', NOW_MS), now - 3600)
    assert.equal(clearSince('day', NOW_MS), now - 86_400)
    assert.equal(clearSince('week', NOW_MS), now - 604_800)
  })

  test('all time has no lower bound', () => {
    assert.equal(clearSince('all', NOW_MS), null)
  })

  test('the clock defaults to now', (t) => {
    t.mock.timers.enable({ apis: ['Date'], now: NOW_MS })
    assert.equal(clearSince('hour'), Math.floor(NOW_MS / 1000) - 3600)
  })

  test('the dialog offers the ranges from shortest to all time', () => {
    assert.deepEqual(
      CLEAR_RANGES.map((r) => r.value),
      ['hour', 'day', 'week', 'all'],
    )
    const bounds = CLEAR_RANGES.map((r) => clearSince(r.value, NOW_MS) ?? -Infinity)
    assert.deepEqual(bounds, [...bounds].sort((a, b) => b - a))
    assert.ok(CLEAR_RANGES.every((r) => r.label.trim() !== ''))
  })
})

describe('the slices of site data', () => {
  test('there is one labelled row per kind, in the same order', () => {
    assert.deepEqual(
      SITE_DATA_KIND_ROWS.map((r) => r.kind),
      ALL_SITE_DATA_KINDS,
    )
    assert.ok(SITE_DATA_KIND_ROWS.every((r) => r.label && r.hint))
  })

  test('the kinds are exactly the variants data/cookies/mod.rs accepts', () => {
    const rust = readSource('src-tauri/src/data/cookies/mod.rs')
    const at = rust.indexOf('pub enum SiteDataKind {')
    const body = rust.slice(at, rust.indexOf('}', at)).replace(/\/\/.*$/gm, '')
    assert.ok(rust.slice(0, at).trimEnd().endsWith('#[serde(rename_all = "snake_case")]'))
    const variants = [...body.matchAll(/^\s*([A-Z]\w*),?\s*$/gm)].map((m) => m[1].toLowerCase())
    assert.deepEqual([...ALL_SITE_DATA_KINDS].sort(), variants.sort())
  })
})

describe('the containers a clear reaches', () => {
  const global = { id: 'g', name: 'Global', kind: 'global' }
  const banking = { id: 'b', name: 'Banking', kind: 'regular' }
  const secret = { id: 'p', name: 'Research', kind: 'private' }
  const state = {
    workspaces: [
      { id: 'home', name: 'Home', container_id: 'g' },
      { id: 'work', name: 'Work', container_id: 'g' },
      { id: 'news', name: 'News', container_id: 'g' },
      { id: 'bank', name: 'Bank', container_id: 'b' },
      { id: 'research', name: 'Research', container_id: 'p' },
    ],
    containers: [global, banking, secret],
  }

  test('this workspace clears its container; all workspaces clear every container', () => {
    assert.deepEqual(siteDataTargets(state, 'workspace', 'bank'), ['b'])
    assert.deepEqual(siteDataTargets(state, 'workspace', 'home'), ['g'])
    assert.deepEqual(siteDataTargets(state, 'all', 'home'), ['g', 'b', 'p'])
  })

  test('no workspace or no state reaches nothing', () => {
    assert.deepEqual(siteDataTargets(state, 'workspace', null), [])
    assert.deepEqual(siteDataTargets(state, 'workspace', 'nope'), [])
    assert.deepEqual(siteDataTargets(undefined, 'all', 'home'), [])
  })

  test('the note names the container and who else uses it', () => {
    assert.equal(
      siteDataNote(state, 'workspace', 'home'),
      'Site data is cleared from the Global container, which Work and News also use.',
    )
    assert.equal(
      siteDataNote(state, 'workspace', 'bank'),
      'Site data is cleared from the Banking container.',
    )
    const pair = { ...state, workspaces: state.workspaces.filter((w) => w.id !== 'news') }
    assert.equal(
      siteDataNote(pair, 'workspace', 'home'),
      'Site data is cleared from the Global container, which Work also uses.',
    )
  })

  test('the note covers a private workspace, every container and an unknown workspace', () => {
    assert.equal(
      siteDataNote(state, 'workspace', 'research'),
      'Site data is cleared from this private workspace.',
    )
    assert.equal(siteDataNote(state, 'all', 'home'), 'Site data is cleared from every container.')
    assert.equal(siteDataNote(state, 'workspace', 'nope'), null)
    assert.equal(siteDataNote(undefined, 'workspace', 'home'), null)
  })
})
