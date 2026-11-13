// A workspace's container (`features/workspaces/lib/containers.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  containerOf,
  isPrivate,
  linkableContainers,
  sharingWith,
} from '../../src/features/workspaces/lib/containers.ts'

const global = { id: 'g', name: 'Global', kind: 'global', privacy_mode: 'balanced', upstream_proxy: null, lockdown: false }
const own = { id: 'c1', name: 'Work', kind: 'regular', privacy_mode: 'strict', upstream_proxy: { kind: 'tor' }, lockdown: true }
const state = {
  workspaces: [{ id: 'w1', container_id: 'c1' }, { id: 'w2', container_id: 'gone' }],
  containers: [global, own],
}

test('a workspace’s pages run in the container it links to', () => {
  assert.equal(containerOf(state, 'w1'), own)
})

test('no workspace, an unknown one or a lost container gives no container', () => {
  assert.equal(containerOf(state, null), undefined)
  assert.equal(containerOf(state, undefined), undefined)
  assert.equal(containerOf(state, 'nope'), undefined)
  assert.equal(containerOf(state, 'w2'), undefined)
  assert.equal(containerOf(undefined, 'w1'), undefined)
})

test('a workspace is private when its container is', () => {
  const secret = { ...own, id: 'p1', name: 'Private', kind: 'private' }
  const withPrivate = {
    workspaces: [...state.workspaces, { id: 'w3', container_id: 'p1' }],
    containers: [global, own, secret],
  }
  assert.equal(isPrivate(withPrivate, 'w3'), true)
  assert.equal(isPrivate(withPrivate, 'w1'), false)
  assert.equal(isPrivate({ ...withPrivate, workspaces: [{ id: 'w4', container_id: 'g' }] }, 'w4'), false)
})

test('an unknown workspace or a lost container is not private', () => {
  assert.equal(isPrivate(state, 'w2'), false)
  assert.equal(isPrivate(state, 'nope'), false)
  assert.equal(isPrivate(state, null), false)
  assert.equal(isPrivate(undefined, 'w1'), false)
})

test('a workspace links only to saved containers, Global first', () => {
  const secret = { ...own, id: 'p1', name: 'Private', kind: 'private' }
  assert.deepEqual(linkableContainers({ ...state, containers: [global, secret, own] }), [global, own])
  assert.deepEqual(linkableContainers(undefined), [])
})

test('the workspaces sharing a container are the others linked to it', () => {
  const linked = {
    workspaces: [
      { id: 'w1', name: 'Home', container_id: 'g' },
      { id: 'w2', name: 'Work', container_id: 'g' },
      { id: 'w3', name: 'Own', container_id: 'c1' },
    ],
  }
  assert.deepEqual(sharingWith(linked, 'w1').map((w) => w.name), ['Work'])
  assert.deepEqual(sharingWith(linked, 'w3'), [])
  assert.deepEqual(sharingWith(linked, 'nope'), [])
  assert.deepEqual(sharingWith(undefined, 'w1'), [])
})
