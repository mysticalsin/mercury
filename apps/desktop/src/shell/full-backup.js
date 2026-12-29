// The full backup to a folder the person chooses, the export of everything, and bringing it back.
import {api} from './api.js'
import {button,clock,date,dialog,field,fields,h,on,toast,$,footer} from './ui.js'
import {open,setting} from './settings-ui.js'
import {can,pickFolder} from '../native.ts'

const when=stamp=>date(stamp)+' · '+clock(stamp)
const count=(value,label)=>value+' '+label+(value===1?'':'s')
const WARNING='Nothing can be brought back without this key. Mercury does not show it again.'
export const fullBackupSetting=()=>setting('Full backup','Notes, Brain, chats, files, tasks, meetings and settings in one locked file, every day, in a folder you choose.',open('Set up or restore','full-backup'))

// A folder is typed, or picked in the Mac app.
export const folderField=(name,label,value='')=>field(name,label,value,'spellcheck="false" required')+
  (can('pickFolder')?button('Choose…','full-pick',name,'btn'):'')
on('full-pick',async(name,el)=>{
  const form=el.closest('.dialog-body')
  const path=await pickFolder('Choose a folder')
  if(path&&path!=='unavailable')$(`[name="${name}"]`,form).value=path
})

const names=left=>`<ul>${left.slice(0,20).map(item=>`<li>${h(item.what)}: ${h(item.why)}</li>`).join('')}</ul>`+
  (left.length>20?`<p>And ${left.length-20} more.</p>`:'')
function onBody(status){
  const problem=status.problem?`<p role="alert">No backup since ${h(when(status.noBackupSince))}. ${h(status.problem)}</p>`:''
  const last=status.lastBackup?'Last backup '+when(status.lastBackup)+', read back and checked.':'No backup yet.'
  const unread=status.unread?`<div role="status"><p>Not in the last backup (${status.unread}):</p>${names(status.missing)}</div>`:''
  return `<p>Daily backups go to ${h(status.folder)}. The last 7 days and 4 weeks are kept.</p>
    ${problem}<p role="status">${h(last)}</p>${unread}
    <div class="flex wrap">${button('Back up now','full-now','','btn')}${button('Switch off','full-off','','quiet')}</div>`
}
function offBody(status){
  if(status.shared)return `<p role="status">${h(status.shared)}</p>`
  return `<p>Choose another disk or a folder that syncs, such as iCloud Drive or OneDrive. The file is locked with a recovery key before it is written there.</p>
    ${folderField('folder','Backup folder')}
    <div><button class="primary" type="submit">Switch on backups</button></div>`
}
async function show(){
  const status=await api('keep')
  dialog('Full backup',`<div class="stack">${status.on?onBody(status):offBody(status)}
    <div class="line"><small>A new Mac, or starting again from a backup or an export</small>${button('Bring everything back','full-bring','','quiet')}</div>
    <footer class="form-end">${button('Close','dismiss','','quiet')}</footer></div>`,
    {width:520,showClose:false,submit:async values=>{
      const {recoveryKey}=await api('keep/on',{folder:values.folder.trim()})
      showKey(recoveryKey)
      return false
    }})
}
function showKey(key){
  dialog('Your recovery key',`<div class="stack"><p>Write this down and keep it somewhere safe, away from this Mac.</p>
    <p><code class="recovery-key">${h(key)}</code></p><p role="alert">${h(WARNING)}</p>
    <footer class="form-end">${button('I have written it down','full-kept','','primary')}</footer></div>`,
    {form:false,width:520,close:false,showClose:false})
}
async function backUp(){
  toast('Backing up…')
  await api('keep/now',{})
  await show()
}
on('full-backup',show)
on('full-kept',backUp)
on('full-now',async(_,el)=>{
  el.disabled=true
  try{await backUp()}
  catch(error){await show();throw error}
})
on('full-off',async()=>{
  await api('keep/off',{})
  toast('Daily backups are off. The files that are there stay.')
  await show()
})

on('full-bring',async()=>{
  const status=await api('keep')
  const latest=status.archives[0]?.file||''
  dialog('Bring everything back',`<p>Your workspace is replaced by the one in the file, after a copy of the present one is made. Notes go into a new or empty folder, so nothing you have now is written over.</p>
    ${field('file','Backup or export file (full path)',latest,'spellcheck="false" required')}
    ${field('key','Recovery key (backups only)','','spellcheck="false" autocomplete="off"')}
    ${folderField('notes','New or empty folder for your notes')}${footer('Bring back')}`,
    {width:520,submit:async values=>{
      brought(await api('keep/bring',{file:values.file.trim(),key:values.key.trim(),notes:values.notes.trim()}))
      return false
    }})
})
function brought(done){
  const signIns=done.signIns.length?`<p>Sign in again, or enter the key again, for:</p><ul>${done.signIns.map(name=>`<li>${h(name)}</li>`).join('')}</ul>`:''
  const missing=done.notIncluded.filter(item=>item.lost)
  const rest=done.notIncluded.filter(item=>!item.lost)
  const left=(missing.length?`<div><p>Not in that file, so not brought back (${missing.length}):</p>${names(missing)}</div>`:'')+
    (rest.length?`<details><summary>What else is never in such a file</summary>${names(rest)}</details>`:'')
  dialog('Almost back',`<div class="stack"><p role="status">${count(done.files,'file')} written to ${h(done.notes)}. Quit Mercury and open it again to finish.</p>
    ${left}${signIns}<p>Switch daily backups on again on this Mac, and choose again which folders agents may use.</p>
    <footer class="form-end">${button('Close','dismiss','','quiet')}</footer></div>`,{form:false,width:520,showClose:false})
}

on('everything-export',()=>{
  dialog('Save everything to a folder',`<p>Notes, tasks, meetings, Brain, chats, files and settings as open files, with a list of what is not in it. Keys and sign-ins are never saved.</p>
    <p class="dialog-hint">This file is not locked. Anyone who has it can read it.</p>
    ${folderField('folder','Folder')}${footer('Save everything')}`,
    {width:520,submit:async values=>{
      const done=await api('keep/everything',{folder:values.folder.trim()})
      dialog('Everything is saved',`<div class="stack"><p role="status">${count(done.files,'file')} in ${h(done.file)}</p>
        <details><summary>What is not in it</summary>${done.notIncluded.map(left=>`<p>${h(left.what)}: ${h(left.why)}</p>`).join('')}</details>
        <footer class="form-end">${button('Close','dismiss','','quiet')}</footer></div>`,{form:false,width:520,showClose:false})
      return false
    }})
})
