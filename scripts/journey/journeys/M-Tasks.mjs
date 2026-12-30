import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { join } from 'node:path'

export default async function tasks({ page, open, reload, vault, log, shot }) {
  const title = 'Journey telescope inspection'
  const file = `Tasks/${title}.md`
  const card = column => page.getByRole('region', { name: column, exact: true })
    .getByRole('listitem').filter({ has: page.getByText(title, { exact: true }) })

  async function onDisk(status) {
    const header = (await readFile(join(vault, file), 'utf8')).split('\n---\n')[0]
    assert.ok(header.includes(`\ntitle: "${title}"\n`), `Missing title in ${file}`)
    assert.ok(header.includes(`\nstatus: "${status}"\n`), `Expected ${status} in ${file}`)
    const id = header.match(/^id: "([^"]+)"$/m)?.[1]
    assert.ok(id, `Missing task id in ${file}`)
    log(`On disk ${file} (${id}) is ${status}`)
    return id
  }

  await open('tasks')
  log(`Add task "${title}"`)
  await page.getByPlaceholder('What needs doing?').fill(title)
  await page.getByRole('button', { name: 'Add task', exact: true }).click()
  await card('To do').waitFor()
  const id = await onDisk('todo')
  await shot('added')

  log('Move the new task from To do to In progress')
  await card('To do').getByRole('button', { name: '→ In progress', exact: true }).click()
  await card('In progress').waitFor()
  await reload()
  await card('In progress').waitFor()
  assert.equal(await card('To do').count(), 0, 'Task must leave To do')
  assert.equal(await onDisk('in-progress'), id, 'Move must preserve the original task id')
  await shot('in-progress-after-reload')
}
