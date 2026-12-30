import assert from 'node:assert/strict'
import { readFile, readdir } from 'node:fs/promises'
import { join } from 'node:path'

// Compare the fixture files themselves, including ciphertext and transcript sidecars.
// Local manifests and per-vault state are deliberately different on the two servers.
async function files(vault) {
  const paths = await readdir(vault, { recursive: true })
  return paths.filter(path => /^(?:(?:Notes|Tasks|Meetings)\/.+\.md|\.rain\/meetings\/.+\.jsonl)$/.test(path)).sort()
}

const tab = (page, name) => page.getByRole('group', { name: 'Notes', exact: true })
  .getByRole('button', { name, exact: true })

async function checkCounts(page, paths) {
  const expected = ['Notes', 'Meetings', 'Tasks'].map(dir => paths.filter(p => p.startsWith(dir + '/')).length)
  const summary = page.getByTestId('lb-vault-view').getByText(/It holds/)
  await summary.waitFor({ state: 'visible' })
  const text = (await summary.innerText()).replace(/\s+/g, ' ')
  const counts = text.match(/It holds (\d+) notes?, (\d+) meetings? and (\d+) tasks?/)
  assert.ok(counts, text)
  assert.deepEqual(counts.slice(1).map(Number), expected, text)
}

export default async function journey({ page, open, shot, log, vault, home, seed, emptyVault, until }) {
  await open('notes')
  await tab(page, 'Vault').click()
  const paths = await files(vault)
  for (const note of seed.notes) assert.ok(paths.includes(note.path), note.path)
  const originals = new Map()
  for (const path of paths) originals.set(path, await readFile(join(vault, path)))
  await checkCounts(page, paths)
  await shot('source-vault')
  const [download] = await Promise.all([
    page.waitForEvent('download'),
    page.getByRole('link', { name: 'Export the vault' }).click(),
  ])
  const zip = join(home, 'mercury-vault.zip')
  await download.saveAs(zip)
  const bytes = await readFile(zip)
  assert.equal(bytes.subarray(0, 4).toString('hex'), '504b0304', 'Expected a ZIP download')
  log(`Downloaded ${download.suggestedFilename()} (${bytes.length} bytes) from the seeded vault`)

  const other = await emptyVault()
  assert.notEqual(other.vault, vault)
  await other.open('notes')
  await tab(other.page, 'Vault').click()
  assert.deepEqual(await files(other.vault), [])
  await checkCounts(other.page, [])
  log('Destination has zero notes, meetings and tasks in the Vault tab and on disk')
  await other.shot('empty-vault')
  const [chooser] = await Promise.all([
    other.page.waitForEvent('filechooser'),
    other.page.getByText('Import a zip', { exact: true }).click(),
  ])
  await chooser.setFiles(zip)
  const receipt = other.page.getByText(/^Imported [1-9]\d* files and removed 0 secrets$/)
  await receipt.waitFor({ state: 'visible' })
  log(await receipt.innerText())
  await other.shot('imported')
  await other.reload()
  await checkCounts(other.page, paths)
  assert.deepEqual(await files(other.vault), paths)
  for (const [path, before] of originals) {
    const after = await readFile(join(other.vault, path))
    assert.ok(before.equals(after), `Changed during export/import: ${path}`)
  }
  log(`After reload, byte-for-byte matches on disk for ${paths.join(', ')}`)

  await tab(other.page, 'Notes').click()
  const list = other.page.getByLabel('Notes list')
  const editor = other.page.getByLabel('Note text', { exact: true })
  for (const { title, body } of seed.notes.slice(0, 2)) {
    await list.getByText(title, { exact: true }).click()
    await editor.waitFor({ state: 'visible' })
    await until(`Imported note “${title}” in editor`, async () => (await editor.inputValue()).trim() === body.trim())
    log(`Reopened “${title}” with its original linked text`)
  }
  await other.shot('reopened-notes')
}
