import {serverRow} from './server-line.js'
import {signedIn} from './local-session.js'
import {serverDevices} from './server-devices.js'
import {api} from './api.js'
import {s,all,path,afterDraw,draw,refresh} from './state.js'
import {on,h,button,clock,date,toast,confirmAction} from './ui.js'
import {version} from '../native.ts'
import {block,setting,open,toggle,muted} from './settings-ui.js'
import {bannerStatus} from './notifications.js'
import {outside} from './native-host.js'
import {macPermissions,thisComputer} from './native-settings.js'
import {computerFolders} from './computer-folders.js'
import {brainFilesRow} from './brain-files.js'
import {tidySetting} from './tidy.js'
import {offered,onServer} from '../place.ts'

const groups={
  uploads:'Original uploads',library:'Pages, drafts and file details',chats:'Conversations and runs',
  brain:'Brain and sources',imports:'Pending imports',revisions:'Previous versions',other:'Other records'
}
function bytes(n){
  if(n==null)return 'Unknown'
  if(n<1000)return n+' B'
  const unit=Math.min(4,Math.floor(Math.log10(n)/3))
  return (n/(1000**unit)).toFixed(2)+' '+['B','KB','MB','GB','TB'][unit]
}
function storage(){
  const {data,error,busy}=s.filters.measurement||{}
  const hint=error || (busy||!data?'Measuring…':[
    data.count+' owned records',date(data.measured)+' at '+clock(data.measured),
    data.revision===s.ws.revision?'':'Workspace changed'
  ].filter(Boolean).join(' · '))
  const summary=data?bytes(data.total):'—'
  const control=button(busy?'Measuring…':error?'Try again':'Measure again','measure','','btn',busy?'disabled':'')
  const lines=data?Object.entries(groups).map(([key,label])=>
    `<div class="line"><span>${label}</span><span>${bytes(data.sizes[key])}</span></div>`).join(''):''
  return block(onServer()?'Storage':'Storage on this computer',
    `<div class="setting-row" aria-live="polite" aria-busy="${!!busy}"><div class="fill">
      <h4>Here in ${h(s.ws.name)} · ${summary}</h4><p class="${error?'danger':''}">${h(hint)}</p></div>${control}</div>`+
    (data?`<div class="storage-list">${lines}${onServer()&&data.free==null?'':`<div class="line"><b>${onServer()?'Free on the server':'Free on this device'}</b>${bytes(data.free)}</div>`}
    <p>Sizes include your visible records in this workspace. Database overhead, account exports and the original files outside this app are excluded.</p></div>`:'')+
    tidySetting()+
    (offered('openAtLogin')?setting('Logs and caches',logHint(),s.filters.logs?.size?button('Clear logs','logs-clear','','btn'):muted('Nothing to clear')):''))
}
// Mercury keeps no cache of pages or previews, so the logs are all there is to clear.
const logHint=()=>s.filters.logs?.size?`${bytes(s.filters.logs.size)} of logs. They hold no words of yours.`:'No logs to clear, and Mercury keeps no page or preview caches.'
async function measureLogs(){
  s.filters.logs={size:s.filters.logs?.size||0}
  const logs=s.filters.logs
  // A copy of Mercury that cannot say shows nothing to clear.
  try{logs.size=(await api('diagnostics')).logs||0}
  catch{return}
  if(s.filters.logs===logs&&logs.size&&s.page==='settings'&&s.id==='devices')draw()
}
on('logs-clear',()=>confirmAction('Clear the logs?','Whoever helps you with a problem has less to go on. Your notes and chats are not touched.','Clear logs',async()=>{
  await api('diagnostics/clear',{})
  delete s.filters.logs
  await measureLogs()
  draw()
  toast('Logs cleared.')
}))
async function measure(redraw=true){
  if(s.filters.measurement?.busy)return
  const result=s.filters.measurement={busy:true,data:s.filters.measurement?.data}
  if(redraw)draw()
  try{result.data=await api(path()+'/storage')}
  catch(error){result.error=error.message}
  finally{
    result.busy=false
    if(s.filters.measurement===result&&s.page==='settings'&&s.id==='devices')draw()
  }
}
afterDraw(()=>{
  if(s.page==='settings'&&s.id==='devices'&&s.ws){
    if(!s.filters.measurement)measure(false)
    if(!s.filters.logs&&offered('openAtLogin'))measureLogs()
  }else{
    delete s.filters.measurement
    delete s.filters.logs
  }
})
on('measure',()=>measure())
on('check-service',async()=>{
  await refresh(true)
  if(s.page!=='settings'||s.id!=='devices')return
  toast('Mercury is reachable. Notifications · '+bannerStatus())
})

function folders(){
  const {folders=[],saveFolders=[]}=s.session.capabilities
  const plans=all('folder')
  const running=plans.filter(f=>folders.includes(f.name)&&!f.paused)
  const destinations=running.filter(f=>saveFolders.includes(f.name))
  const enabled=folders.length||plans.length
  const label=enabled?open('Manage folders','go','brain/folders',true):muted('No folder access')
  const intro=enabled?`${folders.length} enabled here · ${running.length} active · ${destinations.length} set up to save new files. Sync reads the folders you choose. Every new file needs a separate review.`:
    'Only files you add are available here.'+(outside?'':' To sync a private folder, add it under Folders and local tools below. Every file save needs your approval.')
  return setting('Use files outside uploads',intro,label,'','HardDrive')
}
// In a browser on a server nothing belongs to a computer of Mercury's own.
function onThisBrowser(){
  return block('This browser',
    setting('Ask before quitting','Warn before leaving this page while jobs are active.',toggle('quitWarning','Ask before quitting'))+
    setting('Notifications','For notices outside this window.',`<div class="flex">${muted(bannerStatus())}${open('Preferences','go','settings/notifications')}</div>`,'','Bell')+
    setting('Connection','Check the connection and notification access again.',open('Check again','check-service')))+
    storage()+(onServer()?serverDevices():signedIn())
}
export function devices(){
  if(!offered('openAtLogin'))return onThisBrowser()
  return block('This computer',
    (outside?thisComputer():setting('Open when you log in','Only the Mac app can do this.',muted('Unavailable'))+
    setting('Keep this computer awake','Only the Mac app can do this. Work stops while your computer sleeps.',
      muted('Off')))+
    setting('Ask before quitting',outside?'When agents are working.':'Warn before leaving this page while jobs are active.',toggle('quitWarning','Ask before quitting'))+
    (outside?setting('Ask to record calls','When a microphone comes into use, Mercury asks "Record this?". Nothing is recorded until you say yes.',toggle('noticeCalls','Ask to record calls')):''),outside?'':'browser session')+
    block('Permissions',(outside?macPermissions():[
      ['MousePointer2','Accessibility','Point to elements in other apps.'],
      ['Mic','Microphone','Dictate messages and meeting notes.'],
      ['Monitor','Screen Recording','Share a screen with an agent.']
    ].map(([glyph,key,detail])=>setting(key,detail,muted(key==='Microphone'?'Asked when used':'No app access'),'',glyph)).join(''))+
      folders()+brainFilesRow()+computerFolders()+
      setting('Notifications','For notices outside this window.',`<div class="flex">${muted(bannerStatus())}${open('Preferences','go','settings/notifications')}</div>`,'','Bell')+
      setting('Connection','Check the connection and notification access again.',open('Check again','check-service')),
      outside?'':'this browser')+
    block('Updates',setting('Local build','Mercury does not update itself. Install a newer copy when you get one.',muted('No automatic downloads'))+
      setting(version?'Version '+version:'About this copy','What changed, and how to use Mercury.',`<div class="flex">${open('What’s new','whats-new')}${open('Guide','guide')}</div>`))+
    storage()+
    block('Your phone',serverRow('Pair a device'))+
    signedIn()
}
