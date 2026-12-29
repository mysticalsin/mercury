// Settings that exist only in the Mac app: this computer, and what macOS allows.
import * as mac from '../native.ts'
import {s,afterDraw,draw,runs,mine} from './state.js'
import {$,on,guard,h,button,choices,toast,confirmAction} from './ui.js'
import {setting,open,muted} from './settings-ui.js'
import {access as noticeAccess} from './native-notices.js'

const awake=[['off','Off'],['pluggedIn','When plugged in'],['battery','On battery'],['always','Always']]
export const permissions=[
  ['accessibility','MousePointer2','Accessibility','Point to elements in other apps.'],
  ['microphone','Mic','Microphone','Dictate and record meetings.'],
  ['screenRecording','Monitor','Screen Recording','Record the sound of other apps in a meeting. A picture or recording takes in whatever is on screen then, so look before you start.'],
  ['fullDiskAccess','HardDrive','Full Disk Access','Read Notes, Messages and Reminders when you connect them.']
]
export const words={granted:'Allowed',denied:'Blocked',missing:'Not allowed yet'}
let computer=null
const states={}
// Asked for in this session. macOS applies some permissions only to an app that starts again.
const asked=new Set()
const afterRestart=['screenRecording','fullDiskAccess']
// macOS gives these lists a minus button. The others have switches only.
const removable=['accessibility','screenRecording','fullDiskAccess']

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
    (mac.can('keepAwake')?setting('Keep this Mac awake',applies(keepAwake,held),
      `<select aria-label="Keep this Mac awake" data-focus="keep-awake" data-keep-awake>${choices(awake,keepAwake)}</select>`):'')
}
const when={
  off:'Off: this Mac sleeps as usual, even while agents work.',
  pluggedIn:'Only while agents work and this Mac is plugged in.',
  battery:'Only while agents work and this Mac runs on battery.',
  always:'While agents work, plugged in or not.'
}
function applies(choice,held){
  if(choice==='off')return when.off
  return when[choice]+(held?' It is staying awake now.':' It is not held awake now.')+' The display can still turn off, and closing the lid still sleeps it.'
}
export function macPermissions() {
  if(!mac.can('permissions'))return ''
  return permissions.map(([key,glyph,name,why])=>{
    const state=states[key]
    const tried=asked.has(key)&&state&&state!=='granted'
    const restart=tried&&afterRestart.includes(key)&&mac.can('reopen')
    const control=state==='granted'?muted(words.granted):
      `<div class="flex">${muted(words[state]||'Checking…')}${state?open(state==='denied'?'Open System Settings':'Allow','allow-access',key):''}
      ${restart?button('Reopen to finish','reopen-mac','','btn'):''}</div>`
    const stuck=tried&&removable.includes(key)?' Already switched on there and still not allowed? Select Mercury in that list, remove it with the minus button, then add it again from Applications.':''
    return setting(name,why+stuck,control,'',glyph)
  }).join('')
}
/** Changes a setting of this Mac, says so, and offers to put it back. */
async function changeMac(change,said){
  const before=computer&&Object.fromEntries(Object.keys(change).map(key=>[key,computer[key]]))
  await load(change)
  if(!before)return
  const note=document.createElement('div')
  note.className='toast'
  note.innerHTML=h(said)+' '+button('Undo','mac-undo',JSON.stringify(before),'link')
  $('#alerts').append(note)
  setTimeout(()=>note.remove(),10000)
}
on('mac-undo',async(before,el)=>{
  el.closest('.toast')?.remove()
  await load(JSON.parse(before))
  toast('Put back.')
})
on('open-at-login',value=>changeMac({openAtLogin:value==='true'},value==='true'?'Mercury now opens when you log in.':'Mercury no longer opens when you log in.'))
on('hide-from-sharing',value=>changeMac({hideFromSharing:value==='true'},value==='true'?'Mercury now asks to be left out of screen sharing.':'Mercury no longer asks to be left out of screen sharing.'))
on('reopen-mac',()=>{
  const busy=runs().filter(j=>mine(j)&&['queued','running'].includes(j.status)).length
  confirmAction('Reopen Mercury?',busy?(busy===1?'1 task is running and stops':busy+' tasks are running and stop')+' when Mercury closes to reopen.':'Mercury closes and opens again.',
    'Quit and reopen',()=>mac.reopen())
})
on('allow-access',async key=>{
  asked.add(key)
  await mac.askPermission(key)
  await load()
})
on('allow-banners',async()=>{
  await noticeAccess(true)
  draw()
})
document.addEventListener('change',guard(event=>{
  if(event.target.matches('[data-keep-awake]'))return changeMac({keepAwake:event.target.value},'Keep this Mac awake changed.')
}))
