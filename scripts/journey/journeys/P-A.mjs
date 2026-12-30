import assert from 'node:assert/strict'
import { createNote, reopenNote, checkFiles } from '../notes.mjs'

async function sameTitle(ctx) {
  const title = 'Journey inventory'
  const bodies = ['First crate contains a lantern.', 'Second crate contains a compass.']
  await ctx.open('notes')
  for (const body of bodies) await createNote(ctx, title, body)
  await ctx.shot('both-saved')
  await ctx.reload()
  await checkFiles(ctx, title, bodies)
  for (const [index, body] of bodies.entries()) {
    await reopenNote(ctx, title, body)
    await ctx.shot(`reopened-${index + 1}`)
  }
}

async function withoutKey({ origin, log }) {
  // A standalone client sends neither browser credentials nor the launch token.
  const response = await fetch(new URL('/mcp', origin), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/list' }),
    redirect: 'manual',
    signal: AbortSignal.timeout(10000),
  })
  log(`POST /mcp tools/list without a key returned HTTP ${response.status}`)
  await response.body?.cancel()
  assert.equal(response.status, 401, 'POST /mcp without a key must return 401')
}

export default async function safety(ctx) {
  // Always exercise both invariants, even when one fails.
  const results = await Promise.allSettled([withoutKey(ctx), sameTitle(ctx)])
  const failures = results.filter(r => r.status === 'rejected').map(r => r.reason)
  if (failures.length) throw new AggregateError(failures, failures.map(e => e.message).join('\n'))
}
