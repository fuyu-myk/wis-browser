// How the slide renderer pairs a slide's elements with what Quick Look drew
// (`matching` in `src-tauri/swift/SlideScripts.swift`).

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { describe, test } from 'node:test'

const swift = readFileSync(new URL('../../src-tauri/swift/SlideScripts.swift', import.meta.url), 'utf8')
  .replace(/\r\n/g, '\n')
const body = /static let matching = """\n([\s\S]*?)\n"""/.exec(swift)[1].replaceAll('\\\\', '\\')
const { pair } = new Function(`${body}\nreturn { pair }`)()

const [W, H] = [960, 540]
// A shape 96 by 54 px at (96, 54), and Quick Look's picture of it, padded by 20 px.
const at = [0.1, 0.1, 0.1, 0.1]
const padded = (dx = 0, dy = 0) => ({ x: 76 + dx, y: 34 + dy, w: 136, h: 94, pdf: true })

describe('pairing a slide with what Quick Look drew', () => {
  test('a drawn shape takes the padded picture on its middle, and a picture never takes a PDF', () => {
    const list = [{ at, file: 'w1.png' }, { at, geom: { kind: 'box' } }]
    const paired = pair(list, [padded()], W, H)
    assert.deepEqual(paired.pdf, [-1, 0])
    assert.deepEqual(paired.held, [-1, -1])
  })

  test('the master and layout take theirs first, as Quick Look stacks them', () => {
    const list = [{ at, geom: { kind: 'ellipse' } }, { at, behind: true }]
    assert.deepEqual(pair(list, [padded(), padded()], W, H).pdf, [1, 0])
    assert.deepEqual(pair(list, [padded()], W, H).pdf, [-1, 0])
  })

  test('the nearest picture wins, and among equals the first', () => {
    const near = [0.1 + 3 / W, 0.1, 0.1, 0.1]
    const list = [{ at, geom: { kind: 'ellipse' } }, { at: near, geom: { kind: 'ellipse' } }]
    assert.deepEqual(pair(list, [padded(3), padded()], W, H).pdf, [1, 0])
    const twins = [{ at, geom: { kind: 'ellipse' } }, { at, geom: { kind: 'ellipse' } }]
    assert.deepEqual(pair(twins, [padded(), padded()], W, H).pdf, [0, 1])
  })

  test('a nearer pair is made first, so one element does not take another\'s picture', () => {
    // The master's picture sits 2 px off its place; the slide's own shape 1 px off its own and the master's.
    const master = { at, behind: true }
    const own = { at: [0.1 + 1 / W, 0.1, 0.1, 0.1], geom: { kind: 'ellipse' } }
    assert.deepEqual(pair([own, master], [padded(1), padded(2)], W, H).pdf, [0, 1])
  })

  test('a turned shape is found by the box that holds it', () => {
    // 144 by 43.2 px about (324, 57.6), turned a quarter: a box 43.2 by 144.
    const turned = { at: [252 / W, 36 / H, 144 / W, 43.2 / H], rot: 90, geom: { kind: 'polygon', points: [] } }
    const picture = { x: 282.4, y: -34.4, w: 83.2, h: 184, pdf: true }
    assert.deepEqual(pair([turned], [picture], W, H).pdf, [0])
    assert.deepEqual(pair([{ ...turned, rot: 0 }], [picture], W, H).pdf, [-1])
  })

  test('what Quick Look keeps takes a group by overlap, and text exactly at its place', () => {
    const group = { at: [0, 0.7, 0.3, 0.2] }
    const words = { at: [0.3, 0.1, 0.2, 0.1] }
    const tops = [
      { x: -46, y: 358, w: 328, h: 148, pdf: true },
      { x: 288, y: 54, w: 192, h: 54, pdf: false },
    ]
    const paired = pair([group, words], tops, W, H)
    assert.deepEqual(paired.pdf, [0, -1])
    assert.deepEqual(paired.held, [-1, 1])
  })

  test('a photo holds the element at its place, by its box or the box that holds it', () => {
    const photo = { at, file: 'w2.jpg' }
    const tops = [padded(), { x: 96, y: 54, w: 96, h: 54, pdf: false }]
    assert.deepEqual(pair([photo], tops, W, H).held, [1])
    assert.deepEqual(pair([photo], [{ x: 100, y: 54, w: 96, h: 54, pdf: false }], W, H).held, [-1])
  })

  test('a line whose ends reach far may sit further off its picture', () => {
    const line = (reach) => ({ at, geom: { kind: 'path', paths: [] }, line: { color: '#000', width: 0.002, reach } })
    const off = padded(9)
    assert.deepEqual(pair([line(0)], [off], W, H).pdf, [-1])
    assert.deepEqual(pair([line(10)], [off], W, H).pdf, [0])
  })
})
