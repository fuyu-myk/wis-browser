// Which ends of a scroller have content cut off (`lib/scrollEdges.ts`), for the edge blur.

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import {
  EDGE_FADE,
  edgeFade,
  markScrollEdges,
  scrollEdges,
} from '../../src/lib/scrollEdges.ts'

describe('cut-off edges', () => {
  test('content that fits is cut at neither end', () => {
    assert.deepEqual(scrollEdges(0, 200, 200), { start: false, end: false })
  })

  test('at the start only the end is cut', () => {
    assert.deepEqual(scrollEdges(0, 500, 200), { start: false, end: true })
  })

  test('midway both ends are cut', () => {
    assert.deepEqual(scrollEdges(150, 500, 200), { start: true, end: true })
  })

  test('at the end only the start is cut', () => {
    assert.deepEqual(scrollEdges(300, 500, 200), { start: true, end: false })
  })

  test('a rounded offset within a pixel of either end counts as there', () => {
    assert.deepEqual(scrollEdges(0.6, 500, 200), { start: false, end: true })
    assert.deepEqual(scrollEdges(299.4, 500, 200), { start: true, end: false })
  })
})

describe('how far each edge fades', () => {
  test('nothing fades while the content fits', () => {
    assert.deepEqual(edgeFade(0, 200, 200), { start: 0, end: 0 })
  })

  test('an edge fades by how much is past it, up to the full fade', () => {
    assert.deepEqual(edgeFade(10, 500, 200), { start: 10, end: EDGE_FADE })
    assert.deepEqual(edgeFade(295, 500, 200), { start: EDGE_FADE, end: 5 })
  })

  test('an overscrolled edge never fades below nothing', () => {
    assert.deepEqual(edgeFade(-8, 500, 200), { start: 0, end: EDGE_FADE })
    assert.deepEqual(edgeFade(310, 500, 200), { start: EDGE_FADE, end: 0 })
  })
})

function fakeScroller(box) {
  const attrs = new Set()
  const props = new Map()
  let writes = 0
  return {
    ...box,
    attrs,
    props,
    get writes() {
      return writes
    },
    style: {
      getPropertyValue: (name) => props.get(name) ?? '',
      setProperty(name, value) {
        writes += 1
        props.set(name, value)
      },
    },
    toggleAttribute(name, on) {
      if (on) attrs.add(name)
      else attrs.delete(name)
    },
  }
}

describe('marking a scroller', () => {
  test('a vertical list reads its top and height', () => {
    const el = fakeScroller({ scrollTop: 40, scrollHeight: 500, clientHeight: 200 })
    markScrollEdges(el, 'y')
    assert.deepEqual([...el.attrs].sort(), ['data-cut-end', 'data-cut-start'])
  })

  test('a horizontal strip reads its left and width', () => {
    const el = fakeScroller({ scrollLeft: 300, scrollWidth: 500, clientWidth: 200 })
    markScrollEdges(el, 'x')
    assert.deepEqual([...el.attrs], ['data-cut-start'])
  })

  test('marks clear once the content fits', () => {
    const el = fakeScroller({ scrollTop: 40, scrollHeight: 500, clientHeight: 200 })
    markScrollEdges(el, 'y')
    el.scrollTop = 0
    el.scrollHeight = 200
    markScrollEdges(el, 'y')
    assert.equal(el.attrs.size, 0)
  })

  test('marks set how far each end fades', () => {
    const el = fakeScroller({ scrollTop: 10, scrollHeight: 500, clientHeight: 200 })
    markScrollEdges(el, 'y')
    assert.equal(el.props.get('--cut-start'), '10px')
    assert.equal(el.props.get('--cut-end'), `${EDGE_FADE}px`)
  })

  test('an unchanged fade is not written again', () => {
    const el = fakeScroller({ scrollTop: 100, scrollHeight: 500, clientHeight: 200 })
    markScrollEdges(el, 'y')
    const writes = el.writes
    el.scrollTop = 120
    markScrollEdges(el, 'y')
    assert.equal(el.writes, writes)
  })
})
