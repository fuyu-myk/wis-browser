// Checklists in notes: ticking a task and continuing a list on Enter (`features/canvas/lib/canvasTasks.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { continueTask, toggleTask } from '../../src/features/canvas/lib/canvasTasks.ts'

describe('ticking a task', () => {
  const list = 'Trip\n- [ ] Book\n  * [x] Pack\n3) [X] Go'

  test('flips the box on its line and nothing else', () => {
    assert.equal(toggleTask(list, 1), 'Trip\n- [x] Book\n  * [x] Pack\n3) [X] Go')
    assert.equal(toggleTask(list, 2), 'Trip\n- [ ] Book\n  * [ ] Pack\n3) [X] Go')
    assert.equal(toggleTask(list, 3), 'Trip\n- [ ] Book\n  * [x] Pack\n3) [ ] Go')
  })

  test('leaves the text alone when the line is no longer a task', () => {
    assert.equal(toggleTask(list, 0), list)
    assert.equal(toggleTask(list, 9), list)
    assert.equal(toggleTask('- [ ]a', 0), '- [ ]a')
  })
})

describe('Enter on a task line', () => {
  const at = (text) => [text.replace('|', ''), text.indexOf('|')]
  const enter = (text) => continueTask(...at(text))

  test('starts an unticked task with the same indent and marker', () => {
    assert.deepEqual(enter('- [ ] Book|'), { from: 10, to: 10, insert: '\n- [ ] ' })
    assert.deepEqual(enter('Trip\n  * [x] Pack|'), { from: 17, to: 17, insert: '\n  * [ ] ' })
  })

  test('numbers the next task on', () => {
    assert.deepEqual(enter('3. [ ] c|'), { from: 8, to: 8, insert: '\n4. [ ] ' })
    assert.deepEqual(enter('9) [x] c|'), { from: 8, to: 8, insert: '\n10) [ ] ' })
  })

  test('splits the text at the caret', () => {
    assert.deepEqual(enter('- [ ] ab|\nnext'.replace('b|', '|b')), { from: 7, to: 7, insert: '\n- [ ] ' })
  })

  test('on an empty task ends the list, dropping its box', () => {
    assert.deepEqual(enter('- [ ] a\n- [ ] |'), { from: 8, to: 14, insert: '' })
    assert.deepEqual(enter('- [ ]|'), { from: 0, to: 5, insert: '' })
  })

  test('inside a code block, where no box is drawn, leaves Enter alone', () => {
    assert.equal(enter('```\n- [ ] a|'), null)
    assert.equal(enter('```md\n- [ ] a|\n```'), null)
    assert.deepEqual(enter('```\ncode\n```\n- [ ] a|'), { from: 20, to: 20, insert: '\n- [ ] ' })
  })

  test('leaves other lines, and a caret inside the marker, to a plain new line', () => {
    assert.equal(enter('- plain|'), null)
    assert.equal(enter('words|'), null)
    assert.equal(enter('- [|] a'), null)
    assert.equal(enter('|- [ ] a'), null)
  })
})
