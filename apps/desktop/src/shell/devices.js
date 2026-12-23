import {signedIn} from './local-session.js'
import {api} from './api.js'
import {s,all,path,afterDraw,draw,refresh} from './state.js'
import {on,h,button,clock,date,toast} from './ui.js'
import {block,setting,open,toggle,muted} from './settings-ui.js'
import {bannerStatus} from './notifications.js'
import {outside} from './native-host.js'
import {macPermissions,thisComputer} from './native-settings.js'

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
function tidyRow(){
  const t=s.filters.tidy
  const moves=t?.plan?.moves||[]
  const last=t?.last
  if(!moves.length&&!last)return ''
  const preview=moves.length?`<div class="storage-list">${moves.map(m=>
    `<div class="line"><span>${h(m.from)}</span><span>→ ${h(m.to)}</span></div>`).join('')}</div>`:''
  const skipped=(last?.skipped||t?.plan?.skipped||[])
  const skipList=skipped.length?`<div class="storage-list">${skipped.map(k=>
    `<div class="line"><span>${h(k.path)}</span><span>${h(k.reason)}</span></div>`).join('')}</div>`:''
  const detail=moves.length
    ?`${moves.length} note${moves.length===1?'':'s'} would move into subfolders matching their folders in Mercury.`
    :`Moved ${last.moved.length} file${last.moved.length===1?'':'s'}${skipped.length?` · ${skipped.length} skipped`:''}.`
  const controls=[
    moves.length?button(t?.busy?'Moving…':'Move files','tidy-move','','btn primary',t?.busy?'disabled':''):'',
    last?.moved?.length?button(t?.busy?'Undoing…':'Undo','tidy-undo','','btn',t?.busy?'disabled':''):''
  ].filter(Boolean).join(' ')
  return setting('Tidy folders',detail,`<div class="flex">${controls}</div>`)+preview+skipList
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
  return block('Storage on this computer',
    `<div class="setting-row" aria-live="polite" aria-busy="${!!busy}"><div class="fill">
      <h4>Here in ${h(s.ws.name)} · ${summary}</h4><p class="${error?'danger':''}">${h(hint)}</p></div>${control}</div>`+
    (data?`<div class="storage-list">${lines}<div class="line"><b>Free on this device</b>${bytes(data.free)}</div>
    <p>Sizes include your visible records in this workspace. Database overhead, account exports and the original files outside this app are excluded.</p></div>`:'')+
    tidyRow()+
    setting('Old copies of Claude Code and Codex','The local server manages no runtime installations.',
      muted('Nothing to clear'))+
    setting('Logs and caches','No persistent app logs or page preview caches to clear.',
      muted('Nothing to clear')))
}
async function loadTidy(){
  const slot=s.filters.tidy=s.filters.tidy||{busy:false}
  try{
    const res=await api('vault/tidy')
    slot.plan=res?.plan||null
  }catch{
    slot.plan=null
  }
  if(s.page==='settings'&&s.id==='devices')draw()
}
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
    if(!s.filters.tidy)loadTidy()
  }else{
    delete s.filters.measurement
    delete s.filters.tidy
  }
})
on('measure',()=>measure())
on('tidy-move',async()=>{
  const slot=s.filters.tidy=s.filters.tidy||{busy:false}
  if(slot.busy)return
  slot.busy=true;draw()
  try{
    const res=await api('vault/tidy',{})
    slot.last=res.report
    toast(`Moved ${res.report.moved.length} file${res.report.moved.length===1?'':'s'}.`)
    await loadTidy()
  }catch(error){
    toast(error.message||'Couldn’t tidy folders.',true)
  }finally{
    slot.busy=false
    if(s.page==='settings'&&s.id==='devices')draw()
  }
})
on('tidy-undo',async()=>{
  const slot=s.filters.tidy
  if(!slot?.last?.moved?.length||slot.busy)return
  slot.busy=true;draw()
  try{
    const res=await api('vault/tidy/undo',{moved:slot.last.moved})
    slot.last=res.report.skipped?.length?res.report:null
    toast(`Restored ${res.report.moved.length} file${res.report.moved.length===1?'':'s'}.`)
    await loadTidy()
  }catch(error){
    toast(error.message||'Couldn’t undo tidy folders.',true)
  }finally{
    slot.busy=false
    if(s.page==='settings'&&s.id==='devices')draw()
  }
})
on('check-service',async()=>{
  await refresh(true)
  if(s.page!=='settings'||s.id!=='devices')return
  toast('Local server reachable. Notifications · '+bannerStatus())
})

function folders(){
  const {folders=[],saveFolders=[]}=s.session.capabilities
  const plans=all('folder')
  const running=plans.filter(f=>folders.includes(f.name)&&!f.paused)
  const destinations=running.filter(f=>saveFolders.includes(f.name))
  const enabled=folders.length||plans.length
  const label=enabled?open('Manage folders','go','brain/folders',true):muted('No folder access')
  const intro=enabled?`${folders.length} enabled here · ${running.length} active · ${destinations.length} set up to save new files. Sync reads the folders you choose. Every new file needs a separate review.`:
    'Only files you add are available here.'+(outside?'':' This browser cannot grant general access to your computer. To sync a private folder, start the local server with a dedicated folder enabled and choose its files in Brain. File saves need separate setup and your approval each time.')
  return setting('Use files outside uploads',intro,label,'','HardDrive')
}
export function devices(){
  return block('This computer',
    (outside?thisComputer():setting('Open when you log in','Requires a native app. Closing the window leaves the local server running.',muted('Unavailable'))+
    setting('Keep this computer awake','This server cannot prevent sleep. Work stops while your computer sleeps.',
      muted('Off')))+
    setting('Ask before quitting',outside?'When agents are working.':'Warn before leaving this page while jobs are active.',toggle('quitWarning','Ask before quitting')),outside?'':'browser session')+
    block('Permissions',(outside?macPermissions():[
      ['MousePointer2','Accessibility','Point to elements in other apps.'],
      ['Mic','Microphone','Dictate messages and meeting notes.'],
      ['Monitor','Screen Recording','Share a screen with an agent.']
    ].map(([glyph,key,detail])=>setting(key,detail,muted(key==='Microphone'?'Asked when used':'No app access'),'',glyph)).join(''))+
      folders()+
      setting('Notifications','For notices outside this window.',`<div class="flex">${muted(bannerStatus())}${open('Preferences','go','settings/notifications')}</div>`,'','Bell')+
      setting('Local service','Check the connection and notification access again.',open('Check again','check-service')),
      outside?'':'this browser and local service')+
    block('Updates',setting('Local build','Update manually from the Git project.',muted('No automatic downloads')))+
    storage()+
    block('Your phone',setting('Pair a device','Requires a connected service.',muted('Unavailable')))+
    signedIn()
}
