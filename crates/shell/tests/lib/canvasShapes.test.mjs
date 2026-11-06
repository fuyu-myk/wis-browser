// Note shapes: sizes, the room text needs, outlines and arrow anchors
// (`features/canvas/lib/canvasShapes.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import {
  CAP,
  FOLD,
  isDrawn,
  isNoteShape,
  NOTE_SHAPES,
  outline,
  shapeHeight,
  SLANT,
  slantOf,
} from '../../src/features/canvas/lib/canvasShapes.ts'

describe('note shapes', () => {
  test('the six shapes are known and nothing else is', () => {
    assert.deepEqual([...NOTE_SHAPES], ['ellipse', 'diamond', 'sticky', 'pill', 'parallelogram', 'cylinder'])
    assert.equal(isNoteShape('diamond'), true)
    assert.equal(isNoteShape('rect'), false)
    assert.equal(isNoteShape('constructor'), false)
    assert.equal(isNoteShape(undefined), false)
  })
})

describe('the height a shape needs for its text', () => {
  test('a diamond doubles the text height so its corners clear the slopes', () => {
    assert.equal(shapeHeight('diamond', 60, 100), 128)
  })

  test('an ellipse needs about 1.42 times the text height', () => {
    assert.equal(shapeHeight('ellipse', 100, 50), 150)
  })

  test('other shapes need the text block as padded', () => {
    for (const shape of ['sticky', 'pill', 'parallelogram', 'cylinder']) assert.equal(shapeHeight(shape, 90, 40), 90)
  })

  test('a shape is never shorter than the height it was given', () => {
    assert.equal(shapeHeight('diamond', 10, 200), 200)
    assert.equal(shapeHeight('pill', 0, 64), 64)
  })
})

describe('outlines', () => {
  test('a diamond meets the middle of each side, a pixel in', () => {
    assert.deepEqual(outline('diamond', 200, 100), { body: 'M100 1L199 50L100 99L1 50Z' })
  })

  test('a parallelogram leans by the slant', () => {
    assert.deepEqual(outline('parallelogram', 200, 100), {
      body: `M${SLANT + 1} 1L199 1L${199 - SLANT} 99L1 99Z`,
    })
  })

  test('a sticky note folds its corner', () => {
    const { body, detail } = outline('sticky', 200, 200)
    assert.equal(body, `M1 1H199V${200 - FOLD}L${200 - FOLD} 199H1Z`)
    assert.equal(detail, `M${200 - FOLD} ${200 - FOLD}H199L${200 - FOLD} 199Z`)
  })

  test('a cylinder has caps and the front lip of its top', () => {
    const { body, detail } = outline('cylinder', 200, 150)
    assert.equal(body, `M1 ${CAP + 1}A99 ${CAP} 0 0 1 199 ${CAP + 1}V${149 - CAP}A99 ${CAP} 0 0 1 1 ${149 - CAP}Z`)
    assert.equal(detail, `M1 ${CAP + 1}A99 ${CAP} 0 0 0 199 ${CAP + 1}`)
  })

  test('rounded shapes are boxes and draw no outline', () => {
    assert.equal(outline('ellipse', 200, 100), null)
    assert.equal(outline('pill', 200, 100), null)
    assert.deepEqual(
      NOTE_SHAPES.filter(isDrawn),
      NOTE_SHAPES.filter((shape) => outline(shape, 200, 100) !== null),
    )
  })
})

describe('arrow anchors', () => {
  test('only a parallelogram moves its side anchors in, by half the slant', () => {
    assert.equal(slantOf({ shape: 'parallelogram' }), SLANT)
    assert.equal(slantOf({ shape: 'diamond' }), 0)
    assert.equal(slantOf({}), 0)
  })
})
