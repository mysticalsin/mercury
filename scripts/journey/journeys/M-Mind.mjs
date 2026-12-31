import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { join } from 'node:path'

export default async function ({ page, open, reload, shot, log, vault, seed, until }) {
  // Keep dots still for clicking and comparing the canvas with and without direct links.
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await open('graph')
  const graph = page.getByTestId('lb-graph-view')
  const highlight = graph.getByRole('searchbox', { name: 'Highlight a word or name' })
  const summary = graph.locator('.view-header-sub').filter({ hasText: /\b[1-9]\d* links?\b/ })
  await summary.waitFor()
  await highlight.fill('Kestrel')
  log(`Highlighted Kestrel on the map. ${await summary.innerText()}`)
  await shot('map')

  // Capture the graph requested by the UI. A canvas has no DOM element for each dot.
  const [response] = await Promise.all([
    page.waitForResponse(r => new URL(r.url()).pathname === '/api/hindsight/graph'),
    reload(),
  ])
  assert.equal(response.status(), 200)
  const { nodes, edges } = await response.json()
  const notes = seed.notes.slice(0, 2)
  const pair = notes.map(note => {
    const node = nodes.find(n => n.sourceKind === 'note' && n.label === note.title)
    assert.ok(node, `missing map node for ${note.title}`)
    return node
  })
  // Mercury collapses reciprocal wikilinks into one undirected edge.
  const ids = pair.map(n => n.id)
  assert.ok(edges.some(e => e.linkType === 'causal' && e.label === 'links to' &&
    e.from !== e.to && ids.includes(e.from) && ids.includes(e.to)), 'missing direct link between seeded notes')

  await summary.waitFor()
  const canvas = graph.getByRole('img', { name: 'Map of items and their links' })
  const selected = graph.getByLabel('Selected item and missing links')
  for (const name of ['Activity', 'Pattern', 'Summary', 'Same name', 'Similar words', 'Close in time']) {
    await graph.getByRole('button', { name, exact: true, pressed: true }).click()
  }
  // ConstellationCanvas projects the server's 1040 x 600 layout inside these paddings at 1x.
  const { width, height } = await canvas.boundingBox()
  const dots = pair.map(({ fx, fy }) => ({ x: 28 + fx * (width - 56) / 1040, y: 18 + fy * (height - 64) / 600 }))
  for (const [i, position] of dots.entries()) {
    const { title, body, path } = notes[i]
    const file = await readFile(join(vault, path), 'utf8')
    assert.ok(file.includes(body) && file.includes(`[[${notes[1 - i].title}]]`), `missing wikilink in ${path}`)
    await canvas.click({ position })
    await selected.getByRole('heading', { name: title, exact: true }).waitFor()
    await selected.getByText(body, { exact: true }).waitFor()
    log(`Selected ${title} and matched the linked text in ${path}`)
    await shot(`note-${i + 1}`)
  }

  // Sample only the midpoint of this line. Other edges changing must not satisfy this check.
  const direct = graph.getByRole('button', { name: 'Direct link', exact: true })
  await direct.hover()
  const pixels = () => canvas.evaluate((c, [a, b]) => {
    const x = (a.x + b.x) / 2 * c.width / c.clientWidth
    const y = (a.y + b.y) / 2 * c.height / c.clientHeight
    return c.getContext('2d').getImageData(x - 8, y - 8, 16, 16).data.join()
  }, dots)
  const linked = await pixels()
  await direct.click()
  await until('direct link disappears from map', async () => await pixels() !== linked)
  await shot('link-off')
  await direct.click()
  await until('direct link returns to map', async () => await pixels() === linked)
  log(`Direct link between ${ids.join(' and ')} disappeared and returned with the filter`)
  await shot('link-on')
}
