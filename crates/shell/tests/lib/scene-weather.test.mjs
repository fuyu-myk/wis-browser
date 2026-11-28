// Live weather drawn into the landmark scenes (`features/scenes/lib/weather.ts`): rain, snow and lightning take
// their glyphs from each scene's own ramps, and only the scenes that follow weather are drawn through it.

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { SCENE_LIST } from '../../src/features/scenes/lib/catalogue.ts'
import { glyphIn, withWeather } from '../../src/features/scenes/lib/weather.ts'

// What the renderer's glyph pass draws for a ramp and brightness (`renderer.ts`, FIELD and GLYPHS).
const drawn = (ramps, [ramp, a]) => {
  const glyphs = [...ramps[ramp]]
  const code = Math.floor(Math.min(Math.max(a, 0), 1) * 63 + 0.5)
  return glyphs[Math.floor((code / 64) * glyphs.length)]
}

const count = (text, part) => text.split(part).length - 1

describe('weather glyphs', () => {
  const ramps = [' .:', ' -/|\\', " .,':;|!*"]

  test('a glyph is found in the first ramp that has it, at a brightness that draws exactly it', () => {
    assert.equal(glyphIn(ramps, ['|'])[0], 1)
    assert.equal(drawn(ramps, glyphIn(ramps, ['|'])), '|')
    assert.equal(drawn(ramps, glyphIn(ramps, [':'])), ':')
    assert.equal(glyphIn(ramps, [':'])[0], 0)
  })

  test('a scene without the glyph wanted gets the next one named, and one with none of them is refused', () => {
    assert.equal(drawn(ramps, glyphIn(ramps, ['+', '*'])), '*')
    assert.throws(() => glyphIn(ramps, ['#', '@']), /# @/)
    assert.throws(() => glyphIn([' .'], [' ']))
    assert.throws(() => glyphIn([' .', ' .', ' .', ' .', ' |'], ['|']), 'the renderer draws four ramps')
  })

  test('every glyph of a ramp up to 63 long is drawn as itself', () => {
    const pool = [...'!"#$%&()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[]^_`abcdefghijklmnopqrstuvwxyz{|}~']
    for (let n = 2; n <= 63; n++) {
      const ramp = ' ' + pool.slice(0, n - 1).join('')
      for (const glyph of [...ramp].slice(1)) {
        assert.equal(drawn([ramp], glyphIn([ramp], [glyph])), glyph, `${n} ${glyph}`)
      }
    }
  })
})

describe('scenes drawn through the weather', () => {
  const glsl = 'vec4 view(vec2 c, vec2 g, float t, inout int r, inout vec3 b) { return vec4(0.0); }\n'
  const source = { fine: 3, ramps: [' .:|', ' .+*'], glsl }

  test('the scene keeps its ramps and finer backdrop, and its own view is wrapped by one scene function', () => {
    const wrapped = withWeather(source)
    assert.deepStrictEqual(wrapped.ramps, source.ramps)
    assert.equal(wrapped.fine, 3)
    assert.ok(wrapped.glsl.includes(source.glsl))
    assert.equal(count(wrapped.glsl, 'vec4 scene('), 1)
    assert.ok(wrapped.glsl.indexOf('vec4 scene(') > wrapped.glsl.indexOf(source.glsl))
    const helpersAt = wrapped.glsl.indexOf('vec3 wxSky(')
    assert.ok(helpersAt < wrapped.glsl.indexOf(source.glsl), 'helpers come before the scene uses them')
  })

  test('the weather’s own GLSL raises nothing to a power, which GLSL leaves undefined below zero', () => {
    assert.ok(!withWeather(source).glsl.includes('pow('))
  })

  test('the glyphs the weather draws with are the scene’s own', () => {
    const glsl = withWeather(source).glsl
    const constant = (name) => {
      const ramp = Number(glsl.match(new RegExp(`const int WX_${name}_R = (\\d+);`))[1])
      return [ramp, Number(glsl.match(new RegExp(`const float WX_${name} = ([0-9.]+);`))[1])]
    }
    assert.equal(drawn(source.ramps, constant('STREAK')), '|')
    assert.equal(drawn(source.ramps, constant('DROP')), ':')
    assert.equal(drawn(source.ramps, constant('FLAKE')), '*')
    assert.equal(drawn(source.ramps, constant('FLECK')), '+')
    assert.equal(drawn(source.ramps, constant('SPECK')), '.')
    assert.equal(drawn(source.ramps, constant('LEFT')), '|', 'no slant to be had, so an upright bolt')
  })

  test('each landmark that follows weather draws it into its sky and sunlight, and no other scene does', async () => {
    const bare = withWeather(source).glsl
    for (const entry of SCENE_LIST) {
      const { glsl } = await entry.load()
      if (!entry.weather) {
        assert.ok(!glsl.includes('wx'), entry.id)
        continue
      }
      assert.equal(count(glsl, 'vec4 scene('), 1, entry.id)
      assert.ok(glsl.includes('vec4 view('), entry.id)
      for (const hook of ['= wxSky(', 'wxCloud(', 'wxClear()', 'wxSun()', 'wxBolt(', '* wxG']) {
        if (hook === 'wxCloud(' && ['golden-gate', 'yosemite'].includes(entry.id)) continue
        assert.ok(count(glsl, hook) > count(bare, hook), `${entry.id} ${hook}`)
      }
    }
  })

  test('the landmarks draw rain, snow and lightning with the glyphs they meant to', async () => {
    const want = {
      'marina-bay': ['/', '\\'],
      'golden-gate': ['/', '\\'],
      yosemite: ['|', '|'],
      fuji: ['/', '\\'],
    }
    for (const [id, [left, right]] of Object.entries(want)) {
      const { ramps, glsl } = await SCENE_LIST.find((s) => s.id === id).load()
      const constant = (name) => [
        Number(glsl.match(new RegExp(`const int WX_${name}_R = (\\d+);`))[1]),
        Number(glsl.match(new RegExp(`const float WX_${name} = ([0-9.]+);`))[1]),
      ]
      assert.equal(drawn(ramps, constant('STREAK')), '|', id)
      assert.equal(drawn(ramps, constant('FLAKE')), '*', id)
      assert.equal(drawn(ramps, constant('LEFT')), left, id)
      assert.equal(drawn(ramps, constant('RIGHT')), right, id)
    }
  })
})
