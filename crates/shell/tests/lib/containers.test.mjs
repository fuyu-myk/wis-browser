// A workspace's container (`features/workspaces/lib/containers.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  containerEntries,
  containerMarks,
  containerOf,
  containerOnlyFor,
  containerOption,
  containerPointer,
  isPrivate,
  removalMessage,
  linkableContainers,
  routePhrase,
  sharingWith,
  usersLine,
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

test('Settings lists Global, then saved containers in order, then private ones, with who uses each', () => {
  const secret = { ...own, id: 'p1', name: 'Private', kind: 'private' }
  const later = { ...own, id: 'c2', name: 'Banking' }
  const entries = containerEntries({
    workspaces: [
      { id: 'w1', name: 'Home', container_id: 'g' },
      { id: 'w2', name: 'Work', container_id: 'g' },
      { id: 'w3', name: 'Secret', container_id: 'p1' },
    ],
    containers: [secret, global, own, later],
  })
  assert.deepEqual(
    entries.map((e) => [e.container.id, e.users.map((w) => w.name)]),
    [
      ['g', ['Home', 'Work']],
      ['c1', []],
      ['c2', []],
      ['p1', ['Secret']],
    ],
  )
  assert.deepEqual(containerEntries(undefined), [])
})

test('a container row says which workspaces use it', () => {
  assert.equal(usersLine([]), 'No workspace uses it')
  assert.equal(usersLine([{ name: 'Home' }]), 'Used by Home')
  assert.equal(usersLine([{ name: 'Home' }, { name: 'Work' }, { name: 'News' }]), 'Used by Home, Work and News')
})

test('a route is named the way the copy needs it', () => {
  assert.equal(routePhrase(null), 'directly')
  assert.equal(routePhrase({ kind: 'tor' }), 'through Tor')
  assert.equal(routePhrase({ kind: 'socks5', host: '127.0.0.1', port: 9050 }), 'through a SOCKS5 proxy')
})

test('the pointer rows name the container, who shares it and what it sets', () => {
  const shared = { ...global, privacy_mode: 'strict', upstream_proxy: { kind: 'tor' }, lockdown: true }
  assert.equal(
    containerPointer(shared, [{ name: 'Work' }], 'protection'),
    'Global, shared with Work. Strict protection.',
  )
  assert.equal(
    containerPointer(shared, [{ name: 'Work' }, { name: 'News' }], 'network'),
    'Global, shared with Work and News. Routes through Tor, with Lockdown Mode on.',
  )
  assert.equal(containerPointer(global, [], 'network'), 'Global. Routes directly.')
  assert.equal(containerPointer(global, [], 'protection'), 'Global. Balanced protection.')
})

test('a closed container row marks what sets it apart', () => {
  assert.deepEqual(containerMarks(global), [])
  assert.deepEqual(
    containerMarks({ ...own, kind: 'private', upstream_proxy: { kind: 'tor' }, lockdown: true }),
    ['Private', 'Tor', 'Lockdown'],
  )
  assert.deepEqual(
    containerMarks({ ...global, upstream_proxy: { kind: 'socks5', host: '127.0.0.1', port: 9050 } }),
    ['SOCKS5'],
  )
})

test('removing a container says where its workspaces go and what is lost', () => {
  assert.equal(removalMessage([]), 'Its logins and site data are deleted.')
  assert.equal(
    removalMessage([{ name: 'Work' }]),
    'Work moves to Global. The container’s logins and site data are deleted.',
  )
  assert.equal(
    removalMessage([{ name: 'Home' }, { name: 'Work' }]),
    'Home and Work move to Global. The container’s logins and site data are deleted.',
  )
  assert.equal(
    removalMessage([{ name: 'Home' }, { name: 'Work' }, { name: 'News' }]),
    'Home, Work and News move to Global. The container’s logins and site data are deleted.',
  )
})

test('a picker names a private container as private', () => {
  assert.equal(containerOption(global), 'Global')
  assert.equal(containerOption(own), 'Work')
  assert.equal(containerOption({ ...own, name: 'Research', kind: 'private' }), 'Research (private)')
})

test('deleting a workspace can take along only a saved container nothing else uses', () => {
  const work = { ...own, id: 'c2', name: 'Shared' }
  const secret = { ...own, id: 'p1', name: 'Private', kind: 'private' }
  const profile = {
    workspaces: [
      { id: 'w1', container_id: 'c1' },
      { id: 'w2', container_id: 'c2' },
      { id: 'w3', container_id: 'c2' },
      { id: 'w4', container_id: 'g' },
      { id: 'w5', container_id: 'p1' },
    ],
    containers: [global, own, work, secret],
  }
  assert.equal(containerOnlyFor(profile, 'w1'), own)
  assert.equal(containerOnlyFor(profile, 'w2'), undefined, 'shared with w3')
  assert.equal(containerOnlyFor(profile, 'w4'), undefined, 'never Global')
  assert.equal(containerOnlyFor(profile, 'w5'), undefined, 'a private one goes with it anyway')
  assert.equal(containerOnlyFor(profile, 'nope'), undefined)
  assert.equal(containerOnlyFor(undefined, 'w1'), undefined)
})
