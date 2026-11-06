// Colour roles for fenced code blocks (`features/ai/lib/codeTokens.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { codeRuns, grammarFor, MAX_COLOURED_CHARS, MAX_LINE_CHARS, MIN_SLOW_CHARS, SLOW_MS } from '../../src/features/ai/lib/codeTokens.ts'

const roleOf = (runs, text) => runs.find((run) => run.text === text)?.role

describe('fence languages', () => {
  test('common names and short forms find their grammar', () => {
    assert.equal(grammarFor('bash'), 'bash')
    assert.equal(grammarFor('sh'), 'bash')
    assert.equal(grammarFor('zsh'), 'bash')
    assert.equal(grammarFor('py'), 'python')
    assert.equal(grammarFor('rs'), 'rust')
    assert.equal(grammarFor('TS'), 'typescript')
    assert.equal(grammarFor('yml'), 'yaml')
    assert.equal(grammarFor('html'), 'markup')
    assert.equal(grammarFor('c++'), 'cpp')
    assert.equal(grammarFor('c#'), 'csharp')
  })

  test('unknown names, no name and Prism internals have no grammar', () => {
    assert.equal(grammarFor('brainfuck'), null)
    assert.equal(grammarFor(''), null)
    assert.equal(grammarFor('extend'), null)
    assert.equal(grammarFor('insertBefore'), null)
    assert.equal(grammarFor('__proto__'), null)
    assert.equal(grammarFor('constructor'), null)
  })
})

describe('code runs', () => {
  test('a block without a known language stays plain', () => {
    assert.equal(codeRuns('let x = 1', ''), null)
    assert.equal(codeRuns('let x = 1', 'nope'), null)
  })

  test('the runs spell out the block exactly', () => {
    const text = 'fn main() {\n    println!("hi {}", 1); // done\n}\n'
    assert.equal(
      codeRuns(text, 'rust')
        .map((run) => run.text)
        .join(''),
      text,
    )
  })

  test('rust takes the theme roles', () => {
    const runs = codeRuns('#[derive(Debug)]\nfn add<\'a>(x: &\'a str) -> u8 { println!("{}", 1); 2 } // sum', 'rust')
    assert.equal(roleOf(runs, 'fn'), 'keyword')
    assert.equal(roleOf(runs, 'add'), 'function')
    assert.equal(roleOf(runs, 'println!'), 'function')
    assert.equal(roleOf(runs, '"{}"'), 'string')
    assert.equal(roleOf(runs, '2'), 'number')
    assert.equal(roleOf(runs, '// sum'), 'comment')
    assert.equal(roleOf(runs, "'a"), 'function')
    assert.ok(runs.some((run) => run.role === 'type' && run.text.includes('derive')))
  })

  test('python builtins read as constants, plus decorators and f-string expressions', () => {
    const runs = codeRuns('@cache\ndef f(n):\n    return len(f"{n} items")', 'python')
    assert.equal(roleOf(runs, 'def'), 'keyword')
    assert.equal(roleOf(runs, 'len'), 'number')
    assert.equal(roleOf(runs, '@cache'), 'number')
    assert.equal(roleOf(runs, 'n'), null)
    assert.equal(roleOf(runs, ' items"'), 'string')
  })

  test('builtins take the colour VS Code gives them in each language', () => {
    assert.equal(roleOf(codeRuns('echo hi', 'bash'), 'echo'), 'builtin')
    assert.equal(roleOf(codeRuns('let n: number = 1', 'ts'), 'number'), 'keyword')
    assert.equal(roleOf(codeRuns('let n: number = 1', 'tsx'), 'number'), 'keyword')
  })

  test('expressions inside template strings are code, not string', () => {
    const runs = codeRuns('const a = `x ${count} y`', 'ts')
    assert.equal(roleOf(runs, 'count'), null)
    assert.equal(roleOf(runs, '${'), 'punctuation')
    assert.equal(roleOf(runs, '`x '), 'string')
  })

  test('shell variables stay plain inside strings, commands and builtins are coloured', () => {
    const runs = codeRuns('#!/bin/sh\necho "$HOME/x" && cargo build --release', 'bash')
    assert.equal(roleOf(runs, '#!/bin/sh'), 'escape')
    assert.equal(roleOf(runs, 'echo'), 'builtin')
    assert.equal(roleOf(runs, '$HOME'), null)
    assert.equal(roleOf(runs, 'cargo'), 'function')
    assert.equal(roleOf(runs, '&&'), 'operator')
  })

  test('markup tags, attributes and values', () => {
    const runs = codeRuns('<a href="/x">hi &amp; bye</a>', 'html')
    assert.equal(roleOf(runs, 'a'), 'property')
    assert.equal(roleOf(runs, 'href'), 'attr')
    assert.equal(roleOf(runs, '&amp;'), 'escape')
    assert.ok(runs.some((run) => run.role === 'string' && run.text.includes('/x')))
  })

  test('data formats colour their keys', () => {
    assert.equal(roleOf(codeRuns('{"name": true}', 'json'), '"name"'), 'property')
    assert.equal(roleOf(codeRuns('{"name": true}', 'json'), 'true'), 'number')
    assert.equal(roleOf(codeRuns('name: null', 'yaml'), 'name'), 'property')
    assert.equal(roleOf(codeRuns('name: null', 'yaml'), 'null'), 'builtin')
    assert.equal(roleOf(codeRuns('lto = true', 'toml'), 'lto'), 'property')
  })

  test('css at-rules colour the rule, not the whole query', () => {
    const runs = codeRuns('@media (min-width: 1px) { .a { color: red !important; } }', 'css')
    assert.equal(roleOf(runs, '@media'), 'keyword')
    assert.equal(roleOf(runs, '.a'), 'attr')
    assert.equal(roleOf(runs, 'color'), 'property')
    assert.equal(roleOf(runs, '!important'), 'keyword')
    assert.ok(!runs.some((run) => run.role === 'keyword' && run.text.includes('min-width')))
  })

  test('diff lines read as removed and added', () => {
    const runs = codeRuns('-old\n+new\n', 'diff')
    assert.ok(runs.some((run) => run.role === 'deleted' && run.text.includes('old')))
    assert.ok(runs.some((run) => run.role === 'string' && run.text.includes('new')))
  })

  test('neighbouring runs of one role merge', () => {
    const runs = codeRuns('a  b', 'python')
    assert.deepEqual(runs, [{ text: 'a  b', role: null }])
  })

  test('a block with a line past the line cap stays plain', () => {
    assert.equal(codeRuns(`let a = 1\n${'x'.repeat(MAX_LINE_CHARS + 1)}\nlet b = 2`, 'ts'), null)
    assert.notEqual(codeRuns(`let a = 1\n${'x'.repeat(MAX_LINE_CHARS)}\nlet b = 2`, 'ts'), null)
  })

  test('after two slow runs in a row, blocks that long in its grammar stay plain', () => {
    let elapsed = SLOW_MS + 1
    let at = 0
    const clock = () => {
      at += elapsed
      return at
    }
    const slow = 'x := 1\n'.repeat(MIN_SLOW_CHARS / 7 + 1)
    assert.notEqual(codeRuns(slow, 'go', clock), null)
    assert.notEqual(codeRuns(slow, 'go', clock), null)
    assert.notEqual(codeRuns(slow, 'go', clock), null)
    elapsed = 0
    assert.equal(codeRuns(slow + 'y := 2\n', 'go', clock), null)
    assert.equal(codeRuns(slow, 'go', clock), null)
    assert.notEqual(codeRuns('x := 1\n', 'go', clock), null)
    assert.notEqual(codeRuns(slow, 'rust', clock), null)
  })

  test('a one-off pause, or slow short blocks, never switch a grammar off', () => {
    let elapsed = SLOW_MS + 1
    let at = 0
    const clock = () => {
      at += elapsed
      return at
    }
    const block = 'val x = 1\n'.repeat(MIN_SLOW_CHARS / 10 + 1)
    const short = 'val x = 1\n'.repeat(10)
    codeRuns(short, 'kotlin', clock)
    codeRuns(block, 'kotlin', clock)
    elapsed = 0
    codeRuns(block, 'kotlin', clock)
    elapsed = SLOW_MS + 1
    codeRuns(block, 'kotlin', clock)
    codeRuns(short, 'kotlin', clock)
    codeRuns(short, 'kotlin', clock)
    elapsed = 0
    assert.notEqual(codeRuns(block, 'kotlin', clock), null)
    assert.notEqual(codeRuns(short, 'kotlin', clock), null)
  })

  test("a grammar's first run and a large block slow only in proportion never switch it off", () => {
    let at = 0
    const clock = () => {
      at += SLOW_MS + 1
      return at
    }
    const big = `${'SELECT a FROM t;'.repeat(50)}\n`.repeat(12)
    assert.notEqual(codeRuns('SELECT 1;', 'sql', clock), null)
    assert.notEqual(codeRuns('SELECT 1;', 'sql'), null)
    assert.notEqual(codeRuns(big, 'sql', clock), null)
    assert.notEqual(codeRuns(big, 'sql'), null)
  })

  test('a block past the size cap stays plain', () => {
    const full = `${'x'.repeat(99)}\n`.repeat(MAX_COLOURED_CHARS / 100)
    assert.equal(codeRuns(`${full}x`, 'python'), null)
    assert.notEqual(codeRuns(full, 'python'), null)
  })
})
