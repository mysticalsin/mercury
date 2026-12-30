import assert from 'node:assert/strict'
import { readdir, readFile } from 'node:fs/promises'
import { join } from 'node:path'

const list = page => page.getByRole('complementary', { name: 'Notes list' })
const editor = page => page.getByRole('region', { name: 'Note editor' })
const field = (page, name) => editor(page).getByRole('textbox', { name, exact: true })

// A draft also survives a reload. Require a saved list entry and the actual Markdown file.
export async function createNote(ctx, title, body) {
  const { page, log } = ctx
  log(`New note "${title}"`)
  await list(page).getByRole('button', { name: 'New', exact: true }).click()
  await field(page, 'Note title').fill(title)
  await saveText(ctx, body)
}

export async function saveText({ page, log }, body) {
  log(`Save text "${body}"`)
  await field(page, 'Note text').fill(body)
  await editor(page).getByRole('button', { name: 'Save', exact: true }).click()
  await editor(page).getByRole('button', { name: 'Discard', exact: true }).waitFor({ state: 'hidden' })
  await list(page).getByText(body, { exact: true }).waitFor()
}

export async function reopenNote({ page, log }, title, body) {
  // Use the visible preview to distinguish two identically titled notes.
  const card = list(page).getByRole('button')
    .filter({ has: page.getByText(title, { exact: true }) })
    .filter({ has: page.getByText(body, { exact: true }) })
  await card.click()
  await card.and(page.locator('.selected')).waitFor()
  assert.equal(await field(page, 'Note title').inputValue(), title)
  assert.equal((await field(page, 'Note text').inputValue()).trimEnd(), body)
  log(`Reopened "${title}" with "${body}" in the editor`)
}

export async function checkFiles({ vault, log }, title, bodies) {
  const dir = join(vault, 'Notes')
  const ids = new Map()
  for (const file of await readdir(dir, { withFileTypes: true })) {
    if (!file.isFile() || !file.name.endsWith('.md')) continue
    const raw = await readFile(join(dir, file.name), 'utf8')
    const [header, body] = raw.split('\n---\n')
    if (!header.split('\n').includes(`title: "${title}"`)) continue
    const id = header.match(/^id: "([^"]+)"$/m)?.[1]
    assert.ok(id, `Missing note id in ${file.name}`)
    assert.ok(!ids.has(body.trim()), `Duplicate content in ${file.name}`)
    ids.set(body.trim(), id)
    log(`On disk Notes/${file.name} (${id}) contains "${body.trim()}"`)
  }
  assert.deepEqual([...ids.keys()].sort(), [...bodies].sort(), `Saved bodies for "${title}"`)
  assert.equal(new Set(ids.values()).size, bodies.length, 'Distinct note ids on disk')
  return ids
}
