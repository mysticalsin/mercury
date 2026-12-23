// Settings that exist only in the Mac app: this computer, and what macOS allows.
import * as mac from '../native.ts'
import {s,afterDraw,draw} from './state.js'
import {$,on,guard,h,button,choices} from './ui.js'
import {setting,open,muted} from './settings-ui.js'
import {access as noticeAccess} from './native-notices.js'

const awake=[['off','Off'],['pluggedIn','When plugged in'],['battery','On battery'],['always','Always']]
export const permissions=[
  ['accessibility','MousePointer2','Accessibility','Point to elements in other apps.'],
  ['microphone','Mic','Microphone','Dictate and record meetings.'],
  ['screenRecording','Monitor','Screen Recording','Record the sound of other apps in a meeting.'],
  ['fullDiskAccess','HardDrive','Full Disk Access','Read Notes, Messages and Reminders when you connect them.']
]
export const words={granted:'Allowed',denied:'Blocked',missing:'Not allowed yet'}
let computer=null
const states={}

const here=()=>s.ws&&s.page==='settings'&&s.id==='devices'
async function load(change) {
  const next=await mac.computer(change)
  if(next!==mac.unavailable)computer=next
  if(mac.can('permissions'))
    await Promise.all(permissions.map(async([key])=>{states[key]=await mac.permission(key)}))
  if(here())draw()
}
let open_=false
afterDraw(guard(()=>{
  const opened=here()&&!open_
  open_=here()
  if(opened)return load()
}))
window.addEventListener('focus',guard(()=>{if(here())return load()}))

export function thisComputer() {
  const {openAtLogin=false,keepAwake='off',awake:held=false,hideFromSharing=false}=computer||{}
  const login=button('<i></i>','open-at-login',String(!openAtLogin),'switch',
    `role="switch" data-focus="open-at-login" aria-label="Open when you log in" aria-checked="${openAtLogin}" ${computer?'':'disabled'}`)
  const hide=button('<i></i>','hide-from-sharing',String(!hideFromSharing),'switch',
    `role="switch" data-focus="hide-from-sharing" aria-label="Hide Mercury from screen sharing" aria-checked="${hideFromSharing}" ${computer?'':'disabled'}`)
  return setting('Open when you log in','Closing the window leaves Mercury running in the menu bar.',login)+
    setting('Hide Mercury from screen sharing','Asks screen sharing and recording to leave Mercury’s windows out. Some apps on newer versions of macOS may still show them, so check before you share.',hide)+
    (mac.can('keepAwake')?setting('Keep this Mac awake',held?'It stays awake now, because agents are working. The display can still turn off.':
      'While agents work. The display can still turn off, and closing the lid still puts this Mac to sleep.',
      `<select aria-label="Keep this Mac awake" data-focus="keep-awake" data-keep-awake>${choices(awake,keepAwake)}</select>`):'')
}
export function macPermissions() {
  if(!mac.can('permissions'))return ''
  return permissions.map(([key,glyph,name,why])=>{
    const state=states[key]
    const control=state==='granted'?muted(words.granted):
      `<div class="flex">${muted(words[state]||'Checking…')}${state?open(state==='denied'?'Open System Settings':'Allow','allow-access',key):''}</div>`
    return setting(name,why,control,'',glyph)
  }).join('')
}
on('open-at-login',value=>load({openAtLogin:value==='true'}))
on('hide-from-sharing',value=>load({hideFromSharing:value==='true'}))
on('allow-access',async key=>{
  await mac.askPermission(key)
  await load()
})
on('allow-banners',async()=>{
  await noticeAccess(true)
  draw()
})
document.addEventListener('change',guard(event=>{
  if(event.target.matches('[data-keep-awake]'))return load({keepAwake:event.target.value})
}))
