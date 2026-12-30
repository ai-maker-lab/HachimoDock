'use strict'

const test = require('node:test')
const assert = require('node:assert/strict')
const { createFakeCtx, startTestBridge, startTestServer, waitFor } = require('./helpers')

const route = '/account/balance'
const row = { currency: 'CNY', balance: '2.0000' }
const ready = {
  status: 'ready',
  value: [{ currency: 'USD', balance: '-3.6E-7' }],
  bonusWallets: [row, { currency: 'CNY', balance: '0' }],
}
const auth = (server, role = 'wallet') => ({ Authorization: 'Bearer ' + server.tokens[role] })
const get = (server, headers = auth(server)) => fetch(server.url() + route, { headers })

test('only a native wallet capability can request balances, with no arguments or browser access', async t => {
  let calls = 0
  const origin = 'https://example.test'
  const { server, url } = await startTestServer(t, {
    allowedOrigins: [origin],
    accountBalance() { calls++; return ready },
  })
  for (const headers of [{}, { Authorization: 'Bearer fake' }]) {
    assert.equal((await get(server, headers)).status, 401)
  }
  for (const role of ['bus', 'voice', 'relay']) {
    assert.equal((await get(server, auth(server, role))).status, 403)
  }
  const headers = auth(server)
  for (const method of ['GET', 'OPTIONS']) {
    const response = await fetch(url + route, { method, headers: {
      ...headers, Origin: origin, 'Access-Control-Request-Method': 'GET',
    } })
    assert.equal(response.status, 403)
    assert.equal(response.headers.has('access-control-allow-origin'), false)
  }
  assert.equal((await get(server, { ...headers, 'Sec-Fetch-Site': 'cross-site' })).status, 403)
  assert.equal((await fetch(url + route + '?id=123', { headers })).status, 400)
  assert.equal((await fetch(url + route, {
    method: 'POST', headers: { ...headers, 'Content-Type': 'application/json' }, body: '{}',
  })).status, 405)
  assert.equal((await fetch(url + '/sessions', { headers })).status, 403)
  assert.equal(calls, 0)
  await server.close()
  await server.listen(0)
  assert.equal((await get(server, headers)).status, 401, 'old epoch token retired')
  assert.equal((await get(server)).status, 200)
  assert.equal(calls, 1)
})

test('optional account service only receives UI metadata and only wallets reach native code', async t => {
  const ctx = createFakeCtx()
  const { bridge } = await startTestBridge(t, ctx)
  const server = bridge.server
  const calls = []
  let privateReads = 0
  const trap = () => { privateReads++; throw Error('private') }
  ctx.provide('deepseekAccount', {
    get getProfile() { return trap() },
    get getPlatformSession() { return trap() },
    get resolveRequestCredential() { return trap() },
    async getBalance(client) {
      calls.push(client)
      return {
        ...ready, get profile() { return trap() }, toJSON: trap,
        value: [{ ...ready.value[0], get extra() { return trap() }, toJSON: trap }],
      }
    },
  })
  const response = await get(server)
  assert.equal(response.status, 200)
  assert.equal(response.headers.get('cache-control'), 'no-store')
  assert.deepEqual(await response.json(), ready)
  assert.equal(privateReads, 0)
  assert.deepEqual(calls, [{
    version: require('../package.json').version,
    locale: Intl.DateTimeFormat().resolvedOptions().locale,
    timezoneOffsetSeconds: -60 * new Date().getTimezoneOffset(),
  }])
  assert.equal((await get(server)).status, 429)
  assert.equal(calls.length, 1)
  assert.deepEqual(server.events, [])
  assert.deepEqual(ctx.logged, [])
  // Move past the cooldown without polling the real clock.
  for (const service of [undefined, {}, { getBalance: () => null },
    { getBalance: () => { throw Error('private') } },
    { getBalance: async () => { throw Error('private') } }]) {
    ctx.provide('deepseekAccount', service)
    server.walletNext = 0
    const failed = await get(server)
    assert.equal(failed.status, 503)
    assert.deepEqual(await failed.json(), { status: 'failed' })
    assert.equal((await fetch(server.url() + '/sessions', { headers: auth(server, 'bus') })).status, 200)
  }
  assert.deepEqual(ctx.logged, [])
})

test('malformed account data never turns into an apparently valid balance or a partial wallet', async t => {
  let result
  const { server } = await startTestServer(t, { accountBalance: () => result })
  for (result of [null, { ...ready, status: 'failed' }, { ...ready, value: [] , bonusWallets: [] },
    { ...ready, bonusWallets: undefined }, { ...ready, value: Array(17).fill(row) },
    { ...ready, value: [{ currency: 'EUR', balance: '1' }] },
    ...['NaN', '0x10', '1e-999', '1e15', ' ', '1\n', '1.', '0'.repeat(49), 0, true, {}]
      .map(balance => ({ ...ready, value: [{ ...row, balance }] })),
  ]) {
    server.walletNext = 0
    const response = await get(server)
    assert.equal(response.status, 503)
    assert.deepEqual(await response.json(), { status: 'failed' })
  }
  result = { ...ready, value: [] }
  server.walletNext = 0
  assert.deepEqual(await (await get(server)).json(), result)
})

test('a timed-out wallet call cannot overlap, publish a late result, or block other routes', async t => {
  let release
  const { server } = await startTestServer(t, {
    accountBalance: () => new Promise(resolve => { release = resolve }),
  })
  const pending = get(server)
  await waitFor(() => release)
  server.walletNext = 0
  assert.equal((await get(server)).status, 429)
  assert.equal((await fetch(server.url() + '/sessions', { headers: auth(server, 'bus') })).status, 200)
  const timeout = await pending
  assert.equal(timeout.status, 504)
  assert.deepEqual(await timeout.json(), { status: 'failed' })
  assert.equal((await get(server)).status, 429)
  release(ready)
  await waitFor(() => !server.walletPending)
  server.accountBalance = () => null
  assert.equal((await get(server)).status, 503)
  assert.deepEqual(server.events, [])
})
