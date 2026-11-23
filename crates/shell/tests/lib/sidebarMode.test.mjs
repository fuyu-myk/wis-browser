// How the sidebar sits in the window (`lib/sidebarMode.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { sidebarMode } from '../../src/lib/sidebarMode.ts'

describe('sidebarMode', () => {
  test('a sidebar that does not collapse stays fixed', () => {
    assert.equal(sidebarMode({ sidebar_collapsible: false, focus_mode: false }), 'fixed')
  })

  test('a collapsible sidebar floats', () => {
    assert.equal(sidebarMode({ sidebar_collapsible: true, focus_mode: false }), 'floating')
  })

  test('focus mode hides the sidebar whether or not it collapses', () => {
    assert.equal(sidebarMode({ sidebar_collapsible: true, focus_mode: true }), 'hidden')
    assert.equal(sidebarMode({ sidebar_collapsible: false, focus_mode: true }), 'hidden')
  })
})
