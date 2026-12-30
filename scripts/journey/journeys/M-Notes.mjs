import assert from 'node:assert/strict'
import { createNote, saveText, reopenNote, checkFiles } from '../notes.mjs'

export default async function notes(ctx) {
  const title = 'Journey field log'
  const first = 'Observation starts at dawn.'
  const edited = 'Observation moved to noon at the north gate.'
  await ctx.open('notes')
  await createNote(ctx, title, first)
  const before = await checkFiles(ctx, title, [first])
  await ctx.shot('created')
  await saveText(ctx, edited)
  await ctx.reload()
  await reopenNote(ctx, title, edited)
  const after = await checkFiles(ctx, title, [edited])
  assert.equal(after.get(edited), before.get(first), 'Edit must preserve the original note id')
  await ctx.shot('edited-after-reload')
}
