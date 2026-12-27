import {floats} from './native-host.js'
import {marketplacePage} from './marketplace.js'
import {brainPage} from './brain.js'
import {pageChat} from './page-chat.js'
import {artifactPage} from './artifacts.js'
import {settingsPage} from './settings.js'
import {canvasPage} from './canvas.js'
import {todayPage} from './today.js'
import {factoryPage} from './factory.js'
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
import {s,start} from './state.js'
import {host,openWith,showCompanion} from './companion.js'
import {guard} from './ui.js'
import {askCloudAgain} from './cloud-again.js'
import {shell,welcome,applyTheme} from './shell.js'
import {chatPage} from './agents.js'

const pages={today:todayPage,factory:factoryPage,pages:pageChat,marketplace:marketplacePage,brain:brainPage,artifacts:artifactPage,settings:settingsPage,canvas:canvasPage,mind:mindPage,agents:chatPage, rooms:chatPage}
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
