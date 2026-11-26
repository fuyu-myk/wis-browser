// Drop-in text reels (`features/scenes/lib/reel.ts`): each character's glyph in the renderer's ramps, and the
// frames drawn centred on the window-wide grid, the frame picked by the clock.

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { createReel, frameIndex, reelBox, reelGlyphs } from '../../src/features/scenes/lib/reel.ts'

const NAP = {
  name: 'Nap', fps: 4, colour: '#e8e3d8', background: '#0b0d12',
  frames: [[' /\\_/\\', '( -.- )'], [' /\\_/\\', '( o.o )', ' z']],
}
const frame = (over) => ({ hour: 0, year: 0, sun: [0, 0], opts: [0, 0, 0, 0], now: 0, still: false, ...over })
const whole = (cols, rows) => ({ grid: [cols, rows], origin: [0, 0], size: [cols, rows] })

/** The glyph the renderer's glyph pass shows for a cell: its ramp, then the brightness byte read back. */
function shown(ramps, ramp, byte) {
  const n = [...ramps[ramp]].length
  const k = Math.round((byte / 255) * 63)
  return [...ramps[ramp]][Math.floor((k / 64) * n)]
}

/** The text the cells draw, row by row, as the glyph pass would. */
function text(cells, cols, rows, ramps) {
  const out = []
  for (let y = 0; y < rows; y++) {
    let line = ''
    for (let x = 0; x < cols; x++) {
      const o = (y * cols + x) * 4
      line += cells[o + 3] ? shown(ramps, cells[o], cells[o + 1]) : ' '
    }
    out.push(line.trimEnd())
  }
  return out
}

describe('a reel', () => {
  test('puts its characters in ramps, in the order they first appear, 63 to a ramp after a space', () => {
    const { ramps, codes } = reelGlyphs(NAP.frames)
    assert.deepEqual(ramps, [' /\\_(-.)oz'])
    assert.equal(codes.size, 9)
    const many = [Array.from({ length: 130 }, (_, i) => String.fromCodePoint(0x4e00 + i)).join('')]
    const big = reelGlyphs([many])
    assert.deepEqual(big.ramps.map((r) => [...r].length), [64, 64, 5])
    assert.equal(big.ramps[1][1], String.fromCodePoint(0x4e00 + 63))
    assert.deepEqual(reelGlyphs([['   ']]).ramps, [' '])
  })

  test('shows every character as itself through the renderer\'s brightness steps, however many there are', () => {
    for (let total = 1; total <= 252; total++) {
      const chars = Array.from({ length: total }, (_, i) => String.fromCodePoint(0x4e00 + i))
      const { ramps, codes } = reelGlyphs([[chars.slice(0, 100).join('')], [chars.slice(100).join('')]])
      assert.equal(ramps.length, Math.ceil(total / 63), `${total}`)
      for (const c of chars) {
        const [ramp, byte] = codes.get(c)
        assert.equal(shown(ramps, ramp, byte), c, `${total} ${c}`)
      }
    }
  })

  test('gives each code point its own cell, as the Rust core counts them', () => {
    const marked = 'e\u0301\u2764\ufe0f'
    assert.deepEqual(reelBox([[marked]]), [4, 1])
    assert.equal(reelGlyphs([[marked]]).codes.size, 4)
  })

  test('loads a reel of more lines than a call can take arguments', () => {
    const line = (i, r) => (r === i % 130 ? 'xx' : 'x')
    const frames = Array.from({ length: 1000 }, (_, i) => Array.from({ length: 130 }, (_, r) => line(i, r)))
    assert.deepEqual(reelBox(frames), [2, 130])
    assert.equal(createReel({ ...NAP, frames })(frame(), whole(10, 140)).cells.length, 10 * 140 * 4)
  })

  test('is as wide as its widest line and as tall as its tallest frame', () => {
    assert.deepEqual(reelBox(NAP.frames), [7, 3])
    assert.deepEqual(reelBox([[], ['水水']]), [2, 1])
    assert.deepEqual(reelBox([['a'], ['abc', ''], ['ab']]), [3, 2])
  })

  test('picks its frame from the clock at its rate, and the first when still', () => {
    assert.equal(frameIndex(0, 4, 2, false), 0)
    assert.equal(frameIndex(249, 4, 2, false), 0)
    assert.equal(frameIndex(250, 4, 2, false), 1)
    assert.equal(frameIndex(500, 4, 2, false), 0)
    assert.equal(frameIndex(1_700_000_000_250, 4, 3, false), Math.floor((1_700_000_000_250 * 4) / 1000) % 3)
    assert.equal(frameIndex(250, 4, 2, true), 0)
  })

  test('draws its frame centred on the grid in its own colours', () => {
    const { ramps } = reelGlyphs(NAP.frames)
    const out = createReel(NAP)(frame({ now: 250 }), whole(11, 7))
    assert.deepEqual(text(out.cells, 11, 7, ramps), ['', '', '   /\\_/\\', '  ( o.o )', '   z', '', ''])
    assert.deepEqual([...out.mat].map((v) => Math.round(v * 255)), [0xe8, 0xe3, 0xd8, 0x0b, 0x0d, 0x12, 0, 0, 0])
    const first = createReel(NAP)(frame({ now: 0 }), whole(11, 7))
    assert.deepEqual(text(first.cells, 11, 7, ramps).slice(2, 4), ['   /\\_/\\', '  ( -.- )'])
  })

  test('is cropped about its centre when larger than the grid, nothing wrapping into the next row', () => {
    const { ramps } = reelGlyphs(NAP.frames)
    const out = createReel(NAP)(frame({ now: 250 }), whole(3, 1))
    assert.deepEqual(text(out.cells, 3, 1, ramps), ['o.o'])
    const tall = createReel(NAP)(frame({ now: 250 }), whole(3, 3))
    assert.deepEqual(text(tall.cells, 3, 3, ramps), ['\\_/', 'o.o', ''])
  })

  test('leaves the odd column and row of space after the frame, not before it', () => {
    const { ramps } = reelGlyphs(NAP.frames)
    const out = createReel(NAP)(frame({ now: 250 }), whole(12, 8))
    assert.deepEqual(text(out.cells, 12, 8, ramps), ['', '', '   /\\_/\\', '  ( o.o )', '   z', '', '', ''])
  })

  test('gives each pane its part of one reel, and the same cells until the frame or pane changes', () => {
    const draw = createReel(NAP)
    const all = draw(frame({ now: 250 }), whole(11, 7)).cells.slice()
    const part = draw(frame({ now: 250 }), { grid: [11, 7], origin: [5, 2], size: [6, 3] })
    for (let r = 0; r < 3; r++) {
      const from = ((2 + r) * 11 + 5) * 4
      assert.deepEqual(part.cells.subarray(r * 24, (r + 1) * 24), all.subarray(from, from + 24), `${r}`)
    }
    const same = draw(frame({ now: 300 }), { grid: [11, 7], origin: [5, 2], size: [6, 3] })
    assert.equal(same, part)
    assert.notEqual(draw(frame({ now: 300 }), { grid: [11, 7], origin: [4, 2], size: [6, 3] }), part)
    assert.notEqual(draw(frame({ now: 500 }), { grid: [11, 7], origin: [5, 2], size: [6, 3] }), part)
  })
})
