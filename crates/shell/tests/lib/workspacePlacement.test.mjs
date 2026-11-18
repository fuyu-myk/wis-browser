// Where the workspace picker's menus sit in the sidebar (`features/workspaces/lib/placement.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { sidebarSpan } from '../../src/features/workspaces/lib/placement.ts'

const side = (left, width) => ({ left, right: left + width })

test('the workspaces menu takes the sidebar width, inside its margins, as the sidebar slider sets it', () => {
  assert.deepEqual(sidebarSpan(40, side(0, 180), 'fill', 8), { left: 8, width: 164 })
  assert.deepEqual(sidebarSpan(40, side(0, 240), 'fill', 8), { left: 8, width: 224 })
  assert.deepEqual(sidebarSpan(40, side(0, 360), 'fill', 8), { left: 8, width: 344 })
})

test('a menu of its own width sits under its anchor and never past the sidebar', () => {
  assert.deepEqual(sidebarSpan(20, side(0, 360), 190, 8), { left: 20, width: 190 })
  assert.deepEqual(sidebarSpan(200, side(0, 360), 190, 8), { left: 162, width: 190 })
  assert.deepEqual(sidebarSpan(150, side(0, 180), 190, 8), { left: 8, width: 164 })
})

test('a sidebar on the right keeps its menus inside it too', () => {
  assert.deepEqual(sidebarSpan(1010, side(1000, 180), 'fill', 8), { left: 1008, width: 164 })
  assert.deepEqual(sidebarSpan(1150, side(1000, 240), 190, 8), { left: 1042, width: 190 })
})

test('a sidebar narrower than its margins gives a menu no width rather than a negative one', () => {
  assert.deepEqual(sidebarSpan(0, side(0, 10), 'fill', 8), { left: 8, width: 0 })
  assert.deepEqual(sidebarSpan(0, side(0, 10), 190, 8), { left: 8, width: 0 })
})

test('an anchor outside the sidebar never pulls a menu out of it', () => {
  assert.deepEqual(sidebarSpan(-40, side(0, 360), 190, 8), { left: 8, width: 190 })
  assert.deepEqual(sidebarSpan(900, side(0, 240), 'fill', 8), { left: 8, width: 224 })
})
