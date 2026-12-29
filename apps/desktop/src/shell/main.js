import {floats} from './native-host.js'
import {brainPage} from './brain.js'
import {marketplacePage} from './marketplace.js'
import {pageChat} from './page-chat.js'
import {artifactPage} from './artifacts.js'
import {settingsPage} from './settings.js'
import {canvasPage} from './canvas.js'
import {todayPage} from './today.js'
import {mindPage} from './mind.js'
import './editor.js'
import './app-lock.js'
import './share-agent.js'
import './coding-chats.js'
import './live.js'
import './import-agent.js'
import {dock} from "./dock.js"
import {notch} from './notch.js'
import {ask} from './native-windows.js'
import {s,start,draw} from './state.js'
import {host,openWith,showCompanion} from './companion.js'
import {guard,lazyOn,h} from './ui.js'
import {askCloudAgain} from './cloud-again.js'
import {shell,welcome,applyTheme} from './shell.js'
import {chatPage} from './agents.js'

const lazyModules=new Map()
function lazyPage(key, loader, exportName) {
  let loaded=null, loading=false, failed=''
  const load=()=>{
    if (loaded) return Promise.resolve(loaded)
    if (!lazyModules.has(key)) {
      loading=true
      failed=''
      const req=Promise.resolve().then(()=>loader()).then(mod=>{
        loaded=mod[exportName]
        loading=false
        failed=''
        draw()
        return loaded
      }).catch(err=>{
        loading=false
        lazyModules.delete(key)
        failed=err?.message||'Could not load this section. Check your connection and try again.'
        draw()
      })
      lazyModules.set(key, req)
    }
    return lazyModules.get(key)
  }
  return ()=>{
    if (loaded) return loaded()
    if (failed) return `<main class="frame" tabindex="-1" id="page"><div class="load" role="alert">${h(failed)}</div></main>`
    if (!loading) void load()
    return '<main class="frame" tabindex="-1" id="page"><div class="load" role="status">Loading…</div></main>'
  }
}

const loadFactory=()=>import('./factory.js')
const loadCode=()=>import('./code.js')
lazyOn([
  'factory-layer','factory-slide','factory-live','factory-step','factory-play',
  'factory-done','factory-reopen','factory-run-card','factory-dispatch','factory-setup','factory-proof',
  'factory-stage','factory-inspector','factory-recall','factory-reflect','factory-copy-context',
  'factory-dispatch-cited','factory-distill'
], loadFactory)
lazyOn([
  'code-refresh','code-select','code-tab','code-diff-mode','code-file',
  'code-new','code-delete','code-revert','code-commit','code-run-cmd','code-stop','code-launch-cli'
], loadCode)

const pages={
  today:todayPage,
  factory:lazyPage('factory', loadFactory, 'factoryPage'),
  code:lazyPage('code', loadCode, 'codePage'),
  pages:pageChat,
  marketplace:marketplacePage,
  brain:brainPage,
  artifacts:artifactPage,
  settings:settingsPage,
  canvas:canvasPage,
  mind:mindPage,
  agents:chatPage,
  rooms:chatPage,
}
const windows={dock,notch,ask}
function render() {
  if(!s.ws || s.busy) return floats?'':welcome()
  if(host) {
    applyTheme(s.ws.personal)
    return (windows[host.view]||dock)()
  }
  return shell((Object.hasOwn(pages,s.page)?pages[s.page]:chatPage)(),dock())
}
openWith(import.meta.url)
start(render).then(guard(showCompanion)).then(()=>{if(!host)return askCloudAgain()})
