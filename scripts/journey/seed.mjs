import assert from 'node:assert/strict'
import { randomBytes } from 'node:crypto'
import { readFile } from 'node:fs/promises'
import { join } from 'node:path'

// Only the inputs are fixed. Mercury allocates IDs and timestamps and encrypts the locked note.
export const fixture = {
  workspace: 'Journey fixtures',
  notes: [
    { title: 'Kestrel launch', body: 'The Kestrel launch beacon color is amber. See [[Kestrel checklist]].' },
    { title: 'Kestrel checklist', body: 'Check the Kestrel launch beacon at dawn. See [[Kestrel launch]].' },
  ],
  meeting: {
    title: 'Observatory briefing', date: '2026-12-14',
    transcript: 'Ari: The dome inspection is complete.\nDecision: Open the observatory on Friday.',
  },
  tasks: [
    { title: 'Pack the tripod', status: 'todo' },
    { title: 'Calibrate the telescope', status: 'in-progress' },
    { title: 'Charge the radio', status: 'done' },
  ],
  locked: { title: 'Private fixture', body: 'Journey lock sentinel, for the isolated test vault only.' },
}

export async function seedVault(entry, vault, empty, log) {
  const { origin, searchParams } = new URL(entry)
  async function api(path, data) {
    const response = await fetch(origin + '/api/' + path, {
      method: data ? 'POST' : 'GET', redirect: 'error', signal: AbortSignal.timeout(15000),
      headers: { Origin: origin, 'X-Mercury': 'local', 'Content-Type': 'application/json',
        Authorization: 'Bearer ' + searchParams.get('k') },
      body: JSON.stringify(data),
    })
    if (!response.ok) throw Error(`Seed /api/${path} returned HTTP ${response.status}`)
    return response.json()
  }
  const session = await api('session')
  const workspace = session.workspaces[0] ?? await api('workspaces', { name: fixture.workspace })
  // Finish first-run setup without providers, connectors or cloud permissions.
  if (!session.user.prefs.setup) await api('w/' + workspace.id + '/action/setup.finish', {})
  log('Local workspace ready with default privacy settings')
  if (empty) return null

  const seed = structuredClone(fixture)
  async function record(input, item) {
    assert.ok(item.id && item.path)
    const file = await readFile(join(vault, item.path), 'utf8')
    Object.assign(input, { id: item.id, path: item.path })
    log('Seeded ' + item.path)
    return file
  }
  for (const note of seed.notes) {
    const file = await record(note, (await api('notes', note)).note)
    assert.ok(file.includes(note.body))
  }
  const meeting = (await api('meetings', seed.meeting)).meeting
  assert.equal(meeting.transcript.trim(), seed.meeting.transcript)
  const minutes = await record(seed.meeting, meeting)
  assert.ok(minutes.includes(seed.meeting.transcript), 'Transcript missing from meeting Markdown')
  for (const task of seed.tasks) {
    const saved = (await api('tasks', task)).task
    assert.equal(saved.status, task.status)
    const file = await record(task, saved)
    assert.ok(file.includes('status: "' + task.status + '"'), 'Incorrect task state in ' + saved.path)
  }
  const { note } = await api('notes', seed.locked)
  const { note: locked } = await api(`notes/${note.id}/lock`, { passphrase: randomBytes(32).toString('hex') })
  const file = await record(seed.locked, locked)
  assert.ok(locked.locked && file.includes('encrypted_blob:') && !file.includes(seed.locked.body),
    'Expected an encrypted note without the plaintext fixture on disk')
  return seed
}
