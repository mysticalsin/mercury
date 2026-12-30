import { spawn, execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { setTimeout as sleep } from 'node:timers/promises'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { fixture } from './seed.mjs'

const here = 'scripts/journey'
const dist = 'apps/desktop/dist/index.html'
const server = 'target/debug/local-brain'
const desktop = 'apps/desktop/src-tauri/target/debug/mercury-desktop'
const commit = execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim()
const named = process.argv.slice(2)
const files = new Map()
for (const file of readdirSync(join(here, 'journeys'), { withFileTypes: true })) {
  if (!file.isFile() || !/^[\w-]+\.[cm]js$/.test(file.name)) continue
  const name = file.name.slice(0, -4)
  if (files.has(name)) {
    console.error('Duplicate journey name:', name)
    process.exit(2)
  }
  files.set(name, file.name)
}
const available = [...files.keys()].sort()
const which = name => process.env.PATH.split(':').map(dir => join(dir, name)).find(existsSync)
const xvfb = which('xvfb-run') && which('Xvfb') && which('xauth')
const chromium = process.env.JOURNEY_CHROMIUM || which('chromium') || which('chromium-browser') || which('google-chrome')
const driver = join(here, 'node_modules/playwright-core')
const nativeTools = ['dbus-run-session', 'openbox', 'xdotool', 'wmctrl', 'import']
const missing = nativeTools.filter(tool => !which(tool))

if (named[0] === '--doctor') {
  console.log({ commit, available, node: process.version, pnpm: which('pnpm'), cargo: which('cargo'),
    uiBuilt: existsSync(dist), serverBuilt: existsSync(server), desktopBuilt: existsSync(desktop),
    playwright: existsSync(driver), chromium, xvfb: Boolean(xvfb), missingNativeTools: missing })
  process.exit(0)
}
const names = named.length ? [...new Set(named)] : available
if (!names.length || names.some(n => !available.includes(n))) {
  console.error('Usage: scripts/journey/run.sh [journey ...]\nAvailable:', available.join(' '))
  process.exit(2)
}

const builds = new Map()
function build(target, ...args) {
  if (builds.has(target)) {
    if (builds.get(target)) throw builds.get(target)
    return
  }
  if (!process.env.JOURNEY_REBUILD && existsSync(target)) return
  console.log('$', args.join(' '))
  try {
    execFileSync(args[0], args.slice(1), { maxBuffer: 16 * 1024 * 1024 })
    if (!existsSync(target)) throw Error('Missing build output ' + target)
    builds.set(target, null)
  } catch (cause) {
    const error = Error(`${args.join(' ')}: ${cause.code || 'exit ' + cause.status}`)
    const output = [cause.stdout, cause.stderr].filter(Boolean).join('\n') || cause.message
    error.diagnostic = output.slice(-3000).replace(/https?:\/\/[^\s]+/g, '[url]').replace(/(Bearer |token=)\S+/gi, '$1[redacted]')
    builds.set(target, error)
    throw error
  }
}

async function prepare(native) {
  if (!existsSync('apps/desktop/node_modules/.bin/vite') && (!existsSync(dist) || process.env.JOURNEY_REBUILD)) {
    build('apps/desktop/node_modules/.bin/vite', 'pnpm', '--dir', 'apps/desktop', 'install', '--frozen-lockfile')
  }
  build(dist, 'pnpm', '--dir', 'apps/desktop', 'build')
  build(server, 'cargo', 'build', '-p', 'local-brain-server', '--bin', 'local-brain')
  if (native) {
    if (!xvfb || missing.length) throw Error('Native desktop needs ' + [...(!xvfb ? ['Xvfb/xauth'] : []), ...missing].join(', '))
    build(desktop, 'cargo', 'build', '--manifest-path', 'apps/desktop/src-tauri/Cargo.toml', '--bin', 'mercury-desktop')
    return
  }
  build(driver, 'pnpm', '--dir', here, 'install', '--frozen-lockfile', '--ignore-scripts')
  if (chromium) {
    if (!existsSync(chromium)) throw Error('Missing Chromium at ' + chromium)
    return resolve(chromium)
  }
  const executable = (await import('playwright-core')).chromium.executablePath()
  build(executable, 'pnpm', '--dir', here, 'exec', 'playwright-core', 'install', 'chromium')
  return executable
}

let active
let interrupted = false
for (const signal of ['SIGINT', 'SIGTERM']) process.on(signal, () => {
  interrupted = true
  active?.()
})

// The wrapper and worker have a private process group. Give the worker time to
// close Playwright and its servers before removing the home, even on Ctrl-C.
function signalGroup(pid, signal) {
  try { process.kill(-pid, signal); return true }
  catch (error) { if (error.code !== 'ESRCH') throw error; return false }
}

function launch(file, dir, home, browser) {
  const args = [process.execPath, resolve(here, 'drive.mjs'), file, resolve(dir)]
  if (!browser) args.unshift('dbus-run-session', '--')
  if (xvfb) args.unshift('xvfb-run', '-a', '-s', '-screen 0 1920x1200x24 -nolisten tcp')
  // No inherited real vault, session bus, application keys, state directories or desktop profile.
  const env = { PATH: process.env.PATH, LANG: 'C.UTF-8', TZ: 'UTC', HOME: home, TMPDIR: home,
    XDG_CONFIG_HOME: join(home, 'config'), XDG_DATA_HOME: join(home, 'data'), XDG_CACHE_HOME: join(home, 'cache'),
    JOURNEY_CHROMIUM: browser }
  return new Promise((accept, reject) => {
    const child = spawn(args[0], args.slice(1), { env, stdio: ['pipe', 'inherit', 'inherit'], detached: true })
    let force
    active = () => {
      if (force || !child.pid) return
      child.stdin.end()
      force = setTimeout(() => signalGroup(child.pid, 'SIGTERM'), 12000)
    }
    const timer = setTimeout(active, 180000)
    child.once('error', reject)
    child.once('close', async (code, signal) => {
      active = null
      clearTimeout(timer)
      clearTimeout(force)
      if (code === 0 && !force) return accept()
      if (child.pid && signalGroup(child.pid, 'SIGTERM')) {
        for (let i = 0; i < 50 && signalGroup(child.pid, 0); i++) await sleep(100)
        signalGroup(child.pid, 'SIGKILL')
      }
      reject(Error(interrupted ? 'Interrupted' : force ? 'Journey exceeded 180 seconds' : args[0] + ' exited ' + (signal || code)))
    })
  })
}

let worst = 0
for (const name of names) {
  if (interrupted) break
  const root = join('evidence/journey', commit, name)
  mkdirSync(root, { recursive: true })
  const dir = mkdtempSync(join(root, new Date().toISOString().replaceAll(':', '-') + '-'))
  const command = ['scripts/journey/run.sh', ...named].join(' ')
  const write = (file, data) => writeFileSync(join(dir, file), JSON.stringify(data, null, 2) + '\n')
  const home = mkdtempSync(join(tmpdir(), 'mercury-journey-'))
  writeFileSync(join(dir, 'transcript.txt'), `$ ${command}\n${commit} ${name}\n`)
  write('seed.json', { applied: false, fixture })
  let outcome
  try {
    const file = files.get(name)
    // CommonJS browser journeys load only in the worker, under its temporary HOME.
    const native = file.endsWith('.mjs') && (await import(`./journeys/${file}`)).native
    const browser = await prepare(native)
    if (interrupted) throw Error('Interrupted')
    await launch(file, dir, home, browser)
    outcome = JSON.parse(readFileSync(join(home, 'outcome.json'), 'utf8'))
  } catch (error) {
    if (error.diagnostic) writeFileSync(join(dir, 'transcript.txt'), error.diagnostic + '\n', { flag: 'a' })
    outcome = { status: 'UNTESTED', reason: error.message }
  } finally {
    rmSync(home, { recursive: true, force: true })
  }
  const exitCode = { PASS: 0, FAIL: 1, UNTESTED: 2 }[outcome.status]
  const result = { name, command, commit, exitCode, ...outcome, artifact: dir,
    screenshots: readdirSync(dir).filter(path => path.endsWith('.png')).sort() }
  write('result.json', result)
  writeFileSync(join(root, 'result.json'), JSON.stringify(result, null, 2) + '\n')
  const line = `${name} ${outcome.status} (${exitCode}) ${outcome.reason}`
  writeFileSync(join(dir, 'transcript.txt'), line + '\n', { flag: 'a' })
  console.log(line, '\n ', dir)
  if (exitCode && worst !== 1) worst = exitCode
}
process.exitCode = interrupted ? 130 : worst
