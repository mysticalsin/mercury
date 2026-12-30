// The supervisor runs one worker per journey, inside its throwaway HOME and display.
import { execFileSync, spawn } from 'node:child_process'
import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { setTimeout as sleep } from 'node:timers/promises'
import { seedVault } from './seed.mjs'

const [file, dir] = process.argv.slice(2)
const root = process.env.HOME
if (!root || root !== process.env.TMPDIR || !/\/mercury-journey-[\w-]+$/.test(root)) {
  throw Error('Use scripts/journey/run.sh to allocate an isolated home')
}
const children = new Set()
const secrets = new Set()
const clean = text => {
  let safe = String(text).replace(/([?&]k=)[\w.-]+/g, '$1[redacted]')
  for (const secret of secrets) safe = safe.replaceAll(secret, '[redacted]')
  return safe
}
const log = text => appendFileSync(join(dir, 'transcript.txt'), new Date().toISOString() + ' ' + clean(text) + '\n')
const json = (path, value) => writeFileSync(path, JSON.stringify(value, null, 2) + '\n')
const pids = { worker: process.pid, wrapper: process.ppid, servers: [] }
if (process.env.DISPLAY) {
  const display = process.env.DISPLAY.match(/^:(\d+)/)?.[1]
  if (display) pids.xvfb = Number(readFileSync(`/tmp/.X${display}-lock`, 'utf8'))
}
if (pids.xvfb) log('Xvfb PID ' + pids.xvfb)
log(`Worker PID ${process.pid}, HOME ${root}, display ${process.env.DISPLAY || 'headless'}`)

async function until(description, check, timeout = 12000) {
  const deadline = Date.now() + timeout
  do {
    const value = await check()
    if (value) return value
    await sleep(80)
  } while (Date.now() < deadline)
  throw Error('Timed out waiting for ' + description)
}

function launch(binary, args, env) {
  const child = spawn(binary, args, { env, stdio: ['ignore', 'pipe', 'pipe'] })
  children.add(child)
  log(`PID ${child.pid} ${binary} ${args.join(' ')}`)
  child.once('error', e => { child.problem = e.message })
  child.once('exit', (code, signal) => {
    children.delete(child)
    log(`PID ${child.pid} exited ${signal || code}`)
  })
  createInterface({ input: child.stderr }).on('line', line => {
    // Keep server diagnostics. Browser actions below record the requests of interest.
    if (!line.includes(' INFO local_brain_server::telemetry: http_request ')) log(line)
  })
  return child
}

async function stop(child) {
  if (!children.has(child) || !child.pid) return
  child.kill('SIGTERM')
  try { await until('PID ' + child.pid + ' to exit', () => !children.has(child), 4000) }
  catch {
    child.kill('SIGKILL')
    await until('PID ' + child.pid + ' to exit', () => !children.has(child), 3000)
  }
}

let browser
let counter = 0
const captures = []
function screenshot(take) {
  const shot = async label => {
    if (!/^[\w-]+$/.test(label)) throw Error('Invalid screenshot label')
    const file = String(++counter).padStart(2, '0') + '-' + label + '.png'
    await take(join(dir, file))
    log('Screenshot ' + file)
  }
  captures.push(shot)
  return shot
}

async function nativeWindow(env) {
  const run = (tool, ...args) => execFileSync(tool, args, { env, encoding: 'utf8', timeout: 5000 }).trim()
  const manager = launch('openbox', ['--config-file', 'apps/desktop/src-tauri/tests/openbox.xml'], env)
  pids.openbox = manager.pid
  await until('Openbox', () => {
    try { return run('wmctrl', '-m').includes('Openbox') } catch { return false }
  })
  // Use Tauri's own loopback server and UI resources, never MERCURY_DEV_URL.
  const app = launch('apps/desktop/src-tauri/target/debug/mercury-desktop', [], env)
  pids.desktop = app.pid
  app.stdout.resume()
  const x = (...args) => run('xdotool', ...args)
  const window = await until('Mercury window', () => {
    if (!children.has(app)) throw Error('Desktop stopped during startup')
    try { return x('search', '--onlyvisible', '--name', '^Mercury$').split('\n').at(-1) }
    catch { return false }
  }, 30000)
  x('windowactivate', '--sync', window)
  return { x, window, shot: screenshot(path => run('import', '-window', 'root', path)) }
}

async function browserPage(entry) {
  if (!browser) {
    const { chromium } = await import('playwright-core')
    browser = await chromium.launch({ executablePath: process.env.JOURNEY_CHROMIUM,
      headless: !process.env.DISPLAY, handleSIGINT: false, handleSIGTERM: false })
    const session = await browser.newBrowserCDPSession()
    const { processInfo } = await session.send('SystemInfo.getProcessInfo')
    pids.chromium = processInfo.find(p => p.type === 'browser').id
    await session.detach()
    log(`Chromium ${browser.version()} PID ${pids.chromium}`)
  }
  // Each page gets a separate cookie jar, local storage and download directory.
  const page = await browser.newPage({ viewport: { width: 1560, height: 1040 }, locale: 'en-US', timezoneId: 'UTC' })
  page.setDefaultTimeout(12000)
  page.on('pageerror', error => log('Page error: ' + error.message))
  page.on('response', response => {
    const path = new URL(response.url()).pathname
    if (response.status() >= 400 || response.request().method() !== 'GET') {
      log(`${response.request().method()} ${path} -> ${response.status()}`)
    }
  })
  const origin = new URL(entry).origin
  const shot = screenshot(path => page.screenshot({ path, timeout: 5000 }))
  const response = await page.goto(entry, { waitUntil: 'domcontentloaded' })
  if (!response?.ok() || new URL(page.url()).searchParams.has('k')) throw Error('Mercury launch cookie exchange failed')
  const open = async route => {
    log('Open #mind/' + route)
    await page.goto(origin + '/#mind/' + route)
    await page.locator('[data-live="mind"]').waitFor()
  }
  const reload = async () => {
    log('Reload ' + new URL(page.url()).hash)
    await page.reload({ waitUntil: 'domcontentloaded' })
  }
  return { origin, page, shot, open, reload }
}

async function start(native, empty = false) {
  const home = join(root, empty ? 'destination' : 'source')
  const vault = join(home, 'vault')
  // A completely new folder gets a Welcome note. An existing empty Notes folder stays empty.
  mkdirSync(join(vault, 'Notes'), { recursive: true })
  const env = { ...process.env, HOME: home, MERCURY_VAULT: vault, MERCURY_STATE_DIR: join(home, 'state'),
    MERCURY_KEYCHAIN: 'off', HOVER_DATA_DIR: join(home, 'hover'), XDG_CONFIG_HOME: join(home, 'config'),
    XDG_DATA_HOME: join(home, 'data'), XDG_CACHE_HOME: join(home, 'cache') }
  const server = launch('target/debug/local-brain',
    ['serve', '--vault', vault, '--ui-dir', resolve('apps/desktop/dist'), '--host', '127.0.0.1', '--port', '0'], env)
  pids.servers.push(server.pid)
  let entry
  createInterface({ input: server.stdout }).on('line', line => {
    // Never write the URL with its launch credential to evidence.
    if (!line.startsWith('{')) return
    try {
      const url = new URL(JSON.parse(line).url)
      if (url.hostname === '127.0.0.1' && url.protocol === 'http:' && url.searchParams.get('k')) {
        secrets.add(url.searchParams.get('k'))
        entry = url.href
      }
    } catch { /* unrelated JSON log line */ }
  })
  await until('local-brain launch address', () => {
    if (server.problem || !children.has(server)) throw Error(server.problem || 'local-brain exited during startup')
    return entry
  }, 30000)
  log('Serving ' + new URL(entry).origin)
  const seed = await seedVault(entry, vault, empty, log)
  if (!empty) json(join(dir, 'seed.json'), { applied: true, fixture: seed })
  if (native) await stop(server)
  const ui = native ? await nativeWindow(env) : await browserPage(entry)
  return { ...ui, seed, home, vault, log, until, emptyVault: () => start(false, true) }
}

let outcome
let driving = false
let closing
function cleanup() {
  return closing ??= (async () => {
    try { await browser?.close() }
    finally { await Promise.all([...children].map(stop)) }
  })()
}
for (const signal of ['SIGINT', 'SIGTERM']) process.once(signal, () => {
  log('Interrupted by ' + signal)
  cleanup().finally(() => process.exit(130))
})
process.stdin.resume()
process.stdin.once('end', () => process.emit('SIGTERM'))
try {
  const journey = await import(`./journeys/${file}`)
  if (typeof journey.default !== 'function') throw Error(file + ' must export a journey function via export default or module.exports')
  if (file.endsWith('.cjs') && journey.native) throw Error('Native journeys require .mjs')
  const ctx = await start(journey.native)
  driving = true
  await journey.default(ctx)
  if (!counter) await ctx.shot('final')
  outcome = { status: 'PASS', reason: 'Completed all journey assertions' }
} catch (error) {
  log(error.stack)
  for (const capture of captures) await capture('failure').catch(e => log(e.message))
  outcome = { status: driving ? 'FAIL' : 'UNTESTED', reason: clean(error.message) }
} finally {
  process.stdin.destroy()
  await cleanup()
  json(join(root, 'outcome.json'), { ...outcome, pids })
}
