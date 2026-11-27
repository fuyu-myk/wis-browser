// Drop-in scenes (`features/scenes/lib/dropins.ts`): `.wisscene` files the user adds, read when shown and drawn by
// the same renderer as the built-ins.

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { describe, test } from 'node:test'

import {
  DROP_BACKDROP, MAX_REEL_BYTES, MAX_SHADER_BYTES, contentName, inFileLines, isDropSceneId, lostReason, markChecked,
  markLost, shaderSource, wasChecked,
} from '../../src/features/scenes/lib/dropins.ts'

const RUST = readFileSync(new URL('../../../core/src/appearance/scene_file.rs', import.meta.url), 'utf8')
const RUST_REEL = readFileSync(new URL('../../../core/src/appearance/reel_file.rs', import.meta.url), 'utf8')

describe('drop-in scenes', () => {
  test('are known by the shape of their id, as the Rust core checks it', () => {
    assert.ok(isDropSceneId('drop-0123456789ab'))
    const bad = ['drop-0123456789a', 'drop-0123456789abc', 'drop-0123456789AB', 'drop-0123456789ag', 'drop-../../x', '']
    for (const id of [...bad, 'aurora']) {
      assert.ok(!isDropSceneId(id), id)
    }
  })

  test('are refused before reading when larger than the Rust core keeps', () => {
    const kb = Number(RUST.match(/pub const MAX_SCENE_FILE_BYTES: usize = (\d+) \* 1024;/)[1])
    assert.equal(MAX_SHADER_BYTES, kb * 1024)
    const [, a, b] = RUST_REEL.match(/pub const MAX_REEL_FILE_BYTES: usize = (\d+) \* (\d+);/)
    assert.equal(MAX_REEL_BYTES, Number(a) * Number(b))
  })

  test('are named by their file, of either kind', () => {
    assert.equal(contentName({ shader: { name: 'Lava', ramps: [' #'], fine: 1, glsl: '' } }), 'Lava')
    const reel = { name: 'Nap', fps: 4, colour: '#ffffff', background: '#000000', frames: [] }
    assert.equal(contentName({ reel }), 'Nap')
  })

  test('draw their file as the scene, following the clock at the given place', () => {
    const place = { lat: 1, lon: 104, tz: 'Asia/Singapore' }
    const scene = { name: 'Lava', ramps: [' .#'], fine: 2, glsl: '// wisscene 1\nvec4 scene() {}' }
    assert.deepEqual(shaderSource(scene, place), { ramps: [' .#'], glsl: scene.glsl, fine: 2, time: { place } })
    assert.match(DROP_BACKDROP, /^linear-gradient\(/)
  })

  test('report shader errors at the lines of their own file', () => {
    const log = "scene shader: ERROR: 0:47: 'colour' : undeclared identifier\nERROR: 0:52: '' : compilation errors"
    assert.equal(inFileLines(log, 40), "line 7: 'colour' : undeclared identifier\nline 12: '' : compilation errors")
    assert.equal(inFileLines('scene shader: something else', 40), 'something else')
    // An error before the file's own lines carries no line number.
    assert.equal(inFileLines("ERROR: 0:12: 'noise' : redefinition", 40), "'noise' : redefinition")
    const many = Array.from({ length: 9 }, (_, i) => `ERROR: 0:${50 + i}: x`).join('\n')
    assert.equal(inFileLines(many, 40).split('\n').length, 3)
  })

  test('remember, for each version of a file, that it was checked or why it could not be drawn', () => {
    const store = new Map()
    globalThis.window = {
      localStorage: { getItem: (k) => store.get(k) ?? null, setItem: (k, v) => store.set(k, String(v)) },
    }
    try {
      const v1 = { id: 'drop-0123456789ab', name: 'Lava', kind: 'shader', version: 'aa' }
      const v2 = { ...v1, version: 'bb' }
      assert.equal(wasChecked(v1), false)
      markChecked(v1)
      assert.ok(wasChecked(v1) && !wasChecked(v2))
      assert.equal(lostReason(v1), null)
      markLost(v1, 'does not compile:\nline 6: x')
      assert.equal(lostReason(v1), 'does not compile:\nline 6: x')
      assert.equal(lostReason(v2), null)
      assert.equal(lostReason({ ...v1, id: 'drop-0123456789ac' }), null)
    } finally {
      delete globalThis.window
    }
    assert.equal(lostReason({ id: 'drop-0123456789ab', name: 'Lava', kind: 'shader', version: 'aa' }), null)
  })
})
