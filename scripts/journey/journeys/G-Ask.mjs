import assert from 'node:assert/strict'
import { readdir, readFile } from 'node:fs/promises'
import { join } from 'node:path'

export default async function ({ page, open, reload, shot, log, vault, seed }) {
  // The restored shell puts Ask in the Mind graph tab strip.
  await open('graph')
  await page.getByRole('group', { name: 'Mind graph', exact: true })
    .getByRole('button', { name: 'Ask', exact: true }).click()
  const question = 'What color is the Kestrel launch beacon and when should it be checked?'
  log(`Ask "${question}" with the default local settings`)
  await page.getByTestId('lb-mind-ask-input').fill(question)
  await page.getByTestId('lb-mind-ask-submit').click()
  const chat = page.getByTestId('lb-mind-messages')
  const answer = chat.locator('.mind-bubble.assistant')
  await answer.waitFor()
  await shot('answer')

  const dir = join(vault, '.rain/chats')
  const files = (await readdir(dir)).filter(file => file.endsWith('.json'))
  assert.equal(files.length, 1, 'expected one new conversation in the fresh vault')
  const { messages } = JSON.parse(await readFile(join(dir, files[0]), 'utf8'))
  const [asked, reply] = messages
  assert.equal(asked.role, 'user')
  assert.equal(asked.text, question)
  assert.equal(reply.role, 'assistant')
  log(`Saved in .rain/chats/${files[0]} by ${reply.planner}\n${reply.text}`)

  const sources = [/\bamber\b/i, /\bdawn\b/i].map((fact, i) => {
    const { title } = seed.notes[i]
    const source = reply.citations.find(c => c.kind === 'note' && c.title === title)
    assert.ok(source && Number.isInteger(source.index) && source.index > 0, `missing numbered source for ${title}`)
    assert.match(source.excerpt, fact)
    const marker = `[${source.index}]`
    assert.ok(reply.text.includes(marker), `saved answer must cite ${title}`)
    assert.match(reply.text, fact)
    const button = answer.getByRole('button', { name: `${marker} ${title}`, exact: true })
    return { title, fact, marker, button }
  })
  assert.notEqual(sources[0].marker, sources[1].marker, 'each note needs its own source number')
  const checkAnswer = async () => {
    await chat.locator('.mind-bubble.user').getByText(question, { exact: true }).waitFor()
    // Read the answer separately from the source buttons and tool summaries.
    const prose = await answer.locator(':scope > div').first().innerText()
    for (const { title, fact, marker, button } of sources) {
      await button.waitFor()
      assert.ok(prose.split('\n').some(line => fact.test(line) && line.includes(marker)),
        `expected ${title} fact with ${marker} in the answer: ${prose}`)
    }
  }
  await checkAnswer()
  await reload()
  await checkAnswer()
  await shot('reloaded-answer')

  await sources[0].button.click()
  const editor = page.getByTestId('lb-notes-studio')
  const note = seed.notes[0]
  assert.equal(await editor.getByLabel('Note title', { exact: true }).inputValue(), note.title)
  assert.equal((await editor.getByLabel('Note text', { exact: true }).inputValue()).trim(), note.body)
  assert.ok((await readFile(join(vault, note.path), 'utf8')).includes(note.body))
  log(`After reload both numbered sources remain. Opened the launch citation and checked ${note.path}`)
  await shot('cited-note')
}
