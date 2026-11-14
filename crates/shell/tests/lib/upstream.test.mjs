// Inline checks for a workspace's typed upstream proxy (`features/network/upstream.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import {
  DEFAULT_SOCKS5_PORT,
  proxyHostProblem,
  proxyPortProblem,
  routeAsk,
  upstreamMode,
} from '../../src/features/network/upstream.ts'

const SHAPE = 'Enter a host and port only, with no scheme, credentials or path.'
const INVALID = 'That host is not valid.'

describe('routing mode', () => {
  test('no upstream is a direct connection', () => {
    assert.equal(upstreamMode(null), 'off')
  })

  test('the built-in Tor client and a SOCKS5 proxy are told apart', () => {
    assert.equal(upstreamMode({ kind: 'tor' }), 'tor')
    assert.equal(upstreamMode({ kind: 'socks5', host: '127.0.0.1', port: DEFAULT_SOCKS5_PORT }), 'socks5')
  })

  test('the default SOCKS5 port is the local Tor port', () => {
    assert.equal(DEFAULT_SOCKS5_PORT, 9050)
  })
})

describe('proxy host', () => {
  test('hosts a proxy can be dialled at are accepted', () => {
    for (const host of ['127.0.0.1', 'localhost', 'proxy.example.com', '10.0.0.7', ' proxy.example.com ']) {
      assert.equal(proxyHostProblem(host), null, host)
    }
  })

  test('an IPv6 address is accepted bare or bracketed', () => {
    assert.equal(proxyHostProblem('::1'), null)
    assert.equal(proxyHostProblem('[::1]'), null)
    assert.equal(proxyHostProblem('2001:db8::7'), null)
  })

  test('an empty host asks for one', () => {
    assert.equal(proxyHostProblem(''), 'Enter the proxy host.')
    assert.equal(proxyHostProblem('   '), 'Enter the proxy host.')
  })

  test('the length limit is measured in UTF-8 bytes', () => {
    assert.equal(proxyHostProblem('a'.repeat(253)), null)
    assert.equal(proxyHostProblem('a'.repeat(254)), 'That host is too long.')
    // 127 two-byte characters fit in 254 bytes but only 127 UTF-16 units.
    assert.equal(proxyHostProblem('é'.repeat(127)), 'That host is too long.')
  })

  test('a scheme, credentials, path or inner space is refused', () => {
    for (const host of ['socks5://127.0.0.1', 'user:pass@127.0.0.1', '127.0.0.1/path', 'bad host', 'a\tb']) {
      assert.equal(proxyHostProblem(host), SHAPE, host)
    }
  })

  test('a host the URL parser rejects is not valid', () => {
    for (const host of ['[example.com]', '127.0.0.1:9050', 'exa<mple', 'a\\b', '[::1']) {
      assert.equal(proxyHostProblem(host), INVALID, host)
    }
  })

  test('a host is judged by the domain rules url::Host::parse applies', () => {
    for (const host of ['exa%mple.com', '1.2.3.999', 'proxy.1', 'a\x01b', 'a\x7fb', 'xn--a.com', 'a\\', 'example.com\\']) {
      assert.equal(proxyHostProblem(host), INVALID, JSON.stringify(host))
    }
    for (const host of ['münchen.de', 'a%41b.com', '0x7f.1', 'a_b.com']) {
      assert.equal(proxyHostProblem(host), null, host)
    }
  })

  test('a host with hidden characters is refused, as the Rust side refuses it', () => {
    const hosts = [
      'exa\u00admple.com',
      'proxy\u200b.example',
      '\u202eproxy.example',
      'proxy.example\ufeff',
    ]
    for (const host of hosts) {
      assert.equal(proxyHostProblem(host), 'That host has hidden characters.', JSON.stringify(host))
    }
  })

  test('a host carrying a query or fragment is refused, as the Rust side refuses it', () => {
    for (const host of ['proxy.example.com?x', 'proxy#x']) {
      assert.equal(proxyHostProblem(host), 'Enter a host and port only, with no scheme, credentials or path.', host)
    }
  })
})

describe('proxy port', () => {
  test('a port from 1 to 65535 is accepted', () => {
    for (const port of ['1', '9050', '65535', ' 1080 ', '0080']) {
      assert.equal(proxyPortProblem(port), null, port)
    }
  })

  test('an empty port asks for one', () => {
    assert.equal(proxyPortProblem(' '), 'Enter the proxy port.')
  })

  test('anything but digits is not a number', () => {
    for (const port of ['80a', '-1', '+80', '8.5', '1e3', 'ninety']) {
      assert.equal(proxyPortProblem(port), 'The port must be a number.', port)
    }
  })

  test('a port outside 1 to 65535 is refused', () => {
    for (const port of ['0', '65536', '99999999999999999999']) {
      assert.equal(proxyPortProblem(port), 'The port must be between 1 and 65535.', port)
    }
  })
})

describe('asking before a shared container changes route', () => {
  const routes = ' will apply to all workspaces sharing this container.'

  test('a container no other workspace shares changes without asking', () => {
    assert.equal(routeAsk([], { kind: 'tor' }), null)
  })

  test('one other workspace is named, with the route it takes', () => {
    assert.deepEqual(routeAsk([{ name: 'Work' }], { kind: 'tor' }), {
      title: 'Route this container through Tor?',
      message:
        'The workspace “Work” shares the same container as this workspace. Routing this container through Tor' +
        routes,
      confirmLabel: 'Route through Tor',
    })
  })

  test('several are listed, and leaving Tor routes them directly', () => {
    const ask = routeAsk([{ name: 'Home' }, { name: 'Work' }, { name: 'News' }], null)
    assert.equal(ask?.title, 'Route this container directly?')
    assert.equal(
      ask?.message,
      'The workspaces “Home”, “Work” and “News” share the same container as this workspace. Routing this container directly' +
        routes,
    )
    assert.equal(ask?.confirmLabel, 'Route directly')
  })

  test('a SOCKS5 route is named as one', () => {
    const ask = routeAsk([{ name: 'Work' }], { kind: 'socks5', host: '127.0.0.1', port: 9050 })
    assert.equal(ask?.title, 'Route this container through a SOCKS5 proxy?')
    assert.match(ask?.message ?? '', /Routing this container through a SOCKS5 proxy will apply/)
    assert.equal(ask?.confirmLabel, 'Route through SOCKS5')
  })
})
