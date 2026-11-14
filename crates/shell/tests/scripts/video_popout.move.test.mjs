// A tab's page moving to another window: what played before the move plays
// again after it (`video_popout/script.rs`, called from `tabs/handover.rs`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { readSource } from '../support/l3-harness.mjs'
import { loadPopout } from '../support/s3-popoutPage.mjs'

test('video and audio playing before a move play again after it', () => {
  const p = loadPopout({ videos: [{ playing: true }, {}] })
  const [playing, stopped] = p.videos
  const audio = p.addAudio({ playing: true })
  p.markMove()
  playing.paused = true
  audio.paused = true
  p.resumeMove()
  assert.deepEqual([playing.plays, audio.plays, stopped.plays], [1, 1, 0])
})

test('the kick watches 1200ms for a late pause, then stops', () => {
  const p = loadPopout({ videos: [{ playing: true }] })
  const [v] = p.videos
  p.markMove()
  p.resumeMove()
  assert.equal(v.plays, 0)
  p.clock.advance(400)
  v.paused = true
  p.clock.advance(200)
  assert.equal(v.plays, 1)
  p.clock.advance(1200)
  v.paused = true
  p.clock.advance(1200)
  assert.equal(v.plays, 1)
})

test('media that ended or left the page is not kicked, and a refused play is swallowed', () => {
  const p = loadPopout({ videos: [{ playing: true }, { playing: true }, { playing: true }] })
  const [ended, gone, refused] = p.videos
  p.page.playRejects = true
  p.markMove()
  Object.assign(ended, { paused: true, ended: true })
  gone.paused = true
  gone.remove()
  refused.paused = true
  p.resumeMove()
  p.clock.advance(1200)
  assert.deepEqual([ended.plays, gone.plays], [0, 0])
  assert.equal(refused.plays, 1)
})

test('a pause after the kicked media plays again is the user’s and stands', () => {
  const p = loadPopout({ videos: [{ playing: true }] })
  const [v] = p.videos
  p.markMove()
  v.paused = true
  p.resumeMove()
  assert.equal(v.plays, 1)
  p.clock.advance(200)
  v.paused = true
  p.clock.advance(1000)
  assert.equal(v.plays, 1)
})

test('a mark is used once, and a resume without one kicks nothing', () => {
  const p = loadPopout({ videos: [{ playing: true }] })
  const [v] = p.videos
  p.resumeMove()
  p.markMove()
  p.resumeMove()
  p.clock.advance(1200)
  v.paused = true
  p.resumeMove()
  p.clock.advance(1200)
  assert.equal(v.plays, 0)
})

test('a handover marks before the reparent and resumes after it', () => {
  const rust = readSource('src-tauri/src/tabs/handover.rs')
  const mark = rust.indexOf('video_popout::mark_media(')
  const move = rust.indexOf('webview.reparent(window)')
  const resume = rust.indexOf('video_popout::resume_media(')
  assert.ok(mark >= 0 && move > mark && resume > move, `${mark} < ${move} < ${resume}`)
})
