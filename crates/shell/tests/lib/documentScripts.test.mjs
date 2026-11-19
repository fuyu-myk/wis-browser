// The scripts the document renderer runs in Quick Look's page of a Word file
// (`src-tauri/swift/DocumentScripts.swift`) parse: a slip there leaves every
// Word file unreadable, and only the opt-in live renderer tests would see it.

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

const swift = (name) => readFileSync(new URL(`../../src-tauri/swift/${name}`, import.meta.url), 'utf8')

/** The JavaScript a Swift `static let <name> = ... """` string holds. */
function script(source, name) {
  const head = source.indexOf(`static let ${name} = `)
  assert.ok(head >= 0, `${name} is defined`)
  const open = source.indexOf('"""', head) + 3
  const close = source.indexOf('"""', open)
  return source.slice(open, close).replaceAll('\\\\', '\\')
}

const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor

test('the page layout script parses as the body it is called as', () => {
  const pages = script(swift('SlideScripts.swift'), 'lineSpans') + script(swift('DocumentScripts.swift'), 'pages')
  assert.doesNotThrow(() => new AsyncFunction('pageWidth', 'height', 'max', 'layout', pages))
})

test('the page scroll script parses too', () => {
  assert.doesNotThrow(() => new AsyncFunction('at', script(swift('DocumentScripts.swift'), 'showPage')))
})

test('a slip such as a stray continue is caught', () => {
  assert.throws(() => new AsyncFunction('if (true) continue'), SyntaxError)
})
