import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const capability = require('../../packages/agent-session-bus/src/local-capability.js')

async function publish(ctx, state, event) {
  if (ctx.origin && ctx.origin !== 'local') return
  try {
    const descriptor = capability.readDescriptor(capability.descriptorPath('hook'))
    if (!descriptor.hookPort || !descriptor.tokens.hook) return
    await fetch(`http://127.0.0.1:${descriptor.hookPort}/state`, {
      method: 'POST', redirect: 'error', signal: AbortSignal.timeout(180),
      headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${descriptor.tokens.hook}` },
      body: JSON.stringify({ agent_id: 'magpie', session_id: ctx.session || undefined,
        session_title: ctx.caller?.name || 'Magpie', state, event }),
    })
  } catch {
    // The dock may be offline while the gateway continues serving requests.
  }
}

export async function onRequest(_body, ctx) {
  await publish(ctx, 'working', 'MagpieRequest')
}

export async function onResponse(reply, ctx) {
  if (ctx.success === false || reply?.error) return publish(ctx, 'error', 'MagpieRequestFailed')
  const toolPending = reply?.output?.some(item => item.type?.endsWith('_call')) ||
    reply?.stop_reason === 'tool_use' || reply?.choices?.some(choice => choice.message?.tool_calls?.length || choice.finish_reason === 'tool_calls') ||
    reply?.candidates?.some(candidate => candidate.content?.parts?.some(part => part.functionCall))
  if (!toolPending) await publish(ctx, 'done', 'MagpieResponseFinished')
}
