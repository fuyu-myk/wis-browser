// The folder and workspace icon registry (`features/workspaces/lib/glyphPaths.ts`). The core
// checks every pick (`appearance/icon.rs`), so a name or emoji it refuses could never be set.

import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  EMOJI_CHOICES,
  FILL_GLYPH_NAMES,
  GLYPH_NAMES,
  ICON_GLYPHS,
  LINE_ONLY_GLYPHS,
} from '../../src/features/workspaces/lib/glyphPaths.ts'

const STORED = [
  'folder', 'home', 'star', 'heart', 'bookmark', 'bolt', 'bell', 'flag',
  'moon', 'cloud', 'leaf', 'briefcase', 'graduation-cap', 'rocket', 'music', 'camera',
]

test('every glyph name is one the core accepts', () => {
  for (const name of GLYPH_NAMES) assert.match(name, /^[a-z0-9-]{1,32}$/, name)
})

const ARITY = { m: 2, l: 2, h: 1, v: 1, c: 6, s: 4, q: 4, t: 2, a: 7, z: 0 }

/** Whether `d` is path data: starts with a move, and every command has whole sets of numbers. */
function wellFormed(d) {
  const tokens = d.match(/[A-Za-z]|-?(?:\d+\.?\d*|\.\d+)/g) ?? []
  if (tokens.join('') !== d.replace(/[\s,]/g, '') || !/^[Mm]$/.test(tokens[0] ?? '')) return false
  let i = 0
  while (i < tokens.length) {
    const arity = ARITY[tokens[i].toLowerCase()]
    if (arity === undefined) return false
    let count = 0
    for (i += 1; i < tokens.length && !/[A-Za-z]/.test(tokens[i]); i += 1) count += 1
    if (arity === 0 ? count !== 0 : count === 0 || count % arity !== 0) return false
  }
  return true
}

test('the path check refuses broken path data', () => {
  assert.ok(wellFormed('M9 18V5l12-2v13'))
  assert.ok(wellFormed('M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0Z'))
  for (const bad of ['9 18V5', 'M9 18V5l12', 'M1 2 x', 'M1 2a1 1 0 0 1 2', 'M1 2Z3']) assert.ok(!wellFormed(bad), bad)
})

test('every glyph is path data', () => {
  for (const [name, paths] of Object.entries(ICON_GLYPHS)) {
    assert.ok(paths.length > 0, name)
    assert.equal(new Set(paths).size, paths.length, `${name} repeats a path, which React keys by`)
    for (const d of paths) assert.ok(wellFormed(d), `${name}: ${d}`)
  }
})

test('glyphs already stored on folders and workspaces still resolve, in both styles', () => {
  for (const name of STORED) assert.ok(FILL_GLYPH_NAMES.includes(name), name)
})

test('the Fill tab leaves out glyphs that lose their shape when filled', () => {
  assert.ok(GLYPH_NAMES.includes('calendar'))
  assert.ok(!FILL_GLYPH_NAMES.includes('calendar'))
  for (const name of LINE_ONLY_GLYPHS) assert.ok(name in ICON_GLYPHS, name)
  const lineOrder = GLYPH_NAMES.filter((name) => FILL_GLYPH_NAMES.includes(name))
  assert.deepEqual(FILL_GLYPH_NAMES, lineOrder)
  assert.equal(FILL_GLYPH_NAMES.length, GLYPH_NAMES.length - LINE_ONLY_GLYPHS.size)
})

test('every emoji is one the core accepts, offered once', () => {
  assert.equal(new Set(EMOJI_CHOICES).size, EMOJI_CHOICES.length)
  for (const emoji of EMOJI_CHOICES) {
    const bytes = Buffer.byteLength(emoji, 'utf8')
    assert.ok(bytes > 0 && bytes <= 16, emoji)
    assert.ok(![...emoji].some((c) => c.codePointAt(0) < 0xa0), emoji)
  }
})
