// Backups Mercury keeps on this computer, and putting one back.
import {api} from './api.js'
import {button,clock,confirmAction,date,dialog,h,on,toast} from './ui.js'
import {open,setting} from './settings-ui.js'
import {fullBackupSetting} from './full-backup.js'
import {here} from '../place.ts'

const when=stamp=>date(stamp)+' · '+clock(stamp)
const why={daily:'Daily',upgrade:'Before an update',restore:'Before a restore',brought:'Brought back'}
export const backupSetting=()=>setting('Backups','Copies of your workspace kept on '+here()+', to go back to if something goes wrong.',open('Show backups','backups'))+fullBackupSetting()

let listed=[]
function part(d){
  const planned=d.backups.find(copy=>copy.file===d.planned)
  return `<h3>${h(d.name)}</h3>`+
    (d.damaged?`<p role="alert">${h(d.damaged)} Restoring keeps the damaged file under another name.</p>`:'')+
    (d.note?`<p role="status">${h(d.note)}</p>`:'')+
    (planned?`<p role="status">The backup from ${h(when(planned.made))} comes back when you next open Mercury. Quit Mercury and open it again. ${button('Cancel restore','backup-cancel','','quiet')}</p>`:'')+
    (d.backups.map(copy=>`<div class="line"><span class="fill">${h(when(copy.made))} <small>${h(why[copy.kind]||copy.kind)}</small></span>
      ${button('Restore','backup-restore',d.key+'|'+copy.file,'btn',`aria-label="Restore the ${h(d.name)} backup from ${h(when(copy.made))}"`)}</div>`).join('')||
      '<p class="dialog-hint">No backup yet. Mercury makes one when it starts, at most once a day.</p>')+
    `<p class="dialog-hint">Kept in ${h(d.folder)}</p>`
}
async function show(){
  listed=(await api('backups')).databases
  dialog('Backups',listed.map(part).join('')+
    `<footer class="form-end">${button('Close','dismiss','','quiet')}</footer>`,{form:false,width:520,showClose:false})
}
on('backups',show)
on('backup-restore',key=>{
  const [database,file]=key.split('|')
  const source=listed.find(d=>d.key===database)
  const made=when(source.backups.find(copy=>copy.file===file).made)
  confirmAction(`Restore the backup from ${made}?`,
    database==='workspace'?
      'What changed after it will be gone from your workspace. The present state is backed up first. Runs that were under way are not started again. Older backups can still hold text agents read from a note that was locked later.':
      'What Hover learned after it will be gone. Hover stops first.',
    'Restore',async()=>{
      const done=await api('backups/restore',{database,file})
      toast(done.restartNeeded?'Quit Mercury and open it again to finish the restore.':'Restored.')
    },true)
})
on('backup-cancel',async()=>{
  await api('backups/cancel',{})
  await show()
})
