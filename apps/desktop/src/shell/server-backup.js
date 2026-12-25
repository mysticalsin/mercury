// Settings, This server: the last backup, its size and its last check, for the owner.
import {api} from './api.js'
import {s,afterDraw,draw} from './state.js'
import {$,button,h,on,toast,dialog,confirmAction} from './ui.js'
import {block,setting,muted} from './settings-ui.js'
import {onServer} from '../place.ts'

const here=()=>!!onServer()?.owner&&s.ws&&s.page==='settings'&&s.id==='server'

async function load(redraw=true){
  if(!here()||s.filters.backups?.loading)return
  const pending=s.filters.backups={loading:true,report:s.filters.backups?.report}
  if(redraw)draw()
  try{pending.report=await api('admin/status')}
  catch(error){pending.error=error.message}
  pending.loading=false
  if(s.filters.backups===pending&&here())draw()
}
afterDraw(()=>{
  if(!here())delete s.filters.backups
  else if(!s.filters.backups)load(false)
})

const when=at=>new Date(at).toLocaleString(undefined,{dateStyle:'medium',timeStyle:'short'})
export const size=bytes=>bytes<1e6?Math.max(1,Math.round(bytes/1e3))+' KB':bytes<1e9?(bytes/1e6).toFixed(1)+' MB':(bytes/1e9).toFixed(1)+' GB'
const held=c=>[[c.people,'person','people'],[c.notes,'note','notes'],[c.chats,'chat','chats'],[c.files,'file','files']]
  .map(([n,one,many])=>n+' '+(n===1?one:many)).join(', ')

export function serverBackup(){
  const {report,loading,error}=s.filters.backups||{}
  if(error&&!report)return block('Backup',setting('Could not be read',error,button('Try again','backup-refresh','','quiet')))
  if(!report)return block('Backup','<p class="dialog-hint" role="status">Looking for backups…</p>')
  const {newest,checked,problem,keyShown}=report.backup
  const checkedNewest=checked&&newest&&checked.name===newest.name
  const missing=[...new Set([...(newest?.missing||[]),...(checked?.missing||[])])]
  const room=report.room||{}
  const short=room.update===false?'The next update of Mercury would not start: there is too little free room for the backup it makes first. Make the disk larger.':
    room.short?'The disk is running out of room, so new files are refused. Make the disk larger or delete files.':''
  const rows=(short?`<p role="alert" class="danger">${short}</p>`:'')+(problem?`<p role="alert" class="danger">${h(problem)}</p>`:'')+
    (missing.length?`<div role="alert" class="danger"><p>Not in the backup:</p><ul>${missing.map(line=>`<li>${h(line)}</li>`).join('')}</ul></div>`:'')+
    setting('Last backup',newest?when(newest.made)+' · '+size(newest.size)+' · '+held(newest.counts):'None yet. The first one is made by itself in a moment.',
      button('Back up now','backup-now','','quiet'))+
    setting('Last check',!checked?'Not checked yet. A backup counts as good only after it was restored and counted.':
      checked.ok?when(checked.at)+': restored and counted, '+held(checked.counts)+(checkedNewest?'':'. The newest backup is checked within a week.'):
      when(checked.at)+': failed. '+checked.problem,newest?button('Check now','backup-check','','quiet'):'')+
    setting('Backup key','Without it a backup cannot be opened. Keep it somewhere that is not this server.',
      keyShown?button('Make a new key','backup-new-key','','quiet'):button('Show the key once','backup-key','','primary'))+
    setting('Newest backup','Save a copy somewhere else.',newest?button('Download','backup-download','','quiet'):muted('None yet'))+
    setting('Free room on this server','',muted(report.free==null?'Unknown':size(report.free)))
  return block('Backup',rows,'',button(loading?'Checking…':'Refresh','backup-refresh','','quiet',loading?'disabled':''),'',
    'Every night one encrypted file: the database, everybody’s notes folders and the settings. Seven days and four weeks are kept.')
}

async function work(path,done){
  const report=await api(path,{})
  s.filters.backups={report}
  toast(done)
  draw()
}
function shown(key){
  dialog('Backup key',`<p class="dialog-hint">Keep it in your password manager, or on paper, but not on this server. It is not shown again.</p>
    <label class="field">Backup key<input readonly value="${h(key)}" data-link autofocus></label>
    <div class="form-end">${button('Close','dismiss','','quiet')}${button('Copy','copy-link','','primary')}</div>`,
    {form:false,width:520,init:box=>$('[data-link]',box).select()})
}
async function showKey(again){
  const {key}=await api('admin/backup/key',{again})
  shown(key)
  await load()
}
on('backup-refresh',()=>load())
on('backup-now',()=>work('admin/backup','Backup made'))
on('backup-check',()=>work('admin/backup/check','The backup was restored and counted'))
on('backup-key',()=>showKey(false))
on('backup-new-key',()=>confirmAction('Make a new backup key?','Backups from now on are locked with the new key. Older ones still need the old key. A backup with the new key is made at once.','Make a new key',
  ()=>showKey(true)))
on('backup-download',async()=>{
  // The sign-in is asked for before the download: a link could only fail.
  await api('identity/check',{})
  const link=document.createElement('a')
  link.href='/api/admin/backup/newest/file'
  link.download=''
  link.click()
})
