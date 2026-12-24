// The copy of a company server's backups that this Mac keeps: in the settings of a connected
// company. The server decides who may; this page says when the last copy was made, how big it is,
// and since when it is out of date and why.
import {api} from './api.js'
import {button,clock,date,dialog,field,footer,h,on,toast} from './ui.js'
import {folderField} from './full-backup.js'
import {size} from './server-backup.js'

const when=at=>date(at)+' at '+clock(at)
// The page that lists the companies reads them again and draws.
const changed=()=>window.dispatchEvent(new CustomEvent('mercury:companies'))
const act=(label,cmd,id,name)=>button(label,cmd,id,'quiet',`aria-label="${h(label+' for '+name)}"`)

function words(copy){
  const {last}=copy
  const made=!last?'No copy yet.':
    `Last copy ${when(last.made)}, ${size(last.size)}. `+(last.opened?'Opened with the backup key and checked.':
      'Its size and checksum were checked. It was not opened with a backup key.')
  const late=copy.outOfDateSince?`Out of date since ${when(copy.outOfDateSince)}. ${copy.problem}`:''
  return (copy.running?'<p role="status">Copying now. Look again in a moment to see how it went.</p>':'')+
    (late?`<p role="alert" class="danger">${h(late)}</p>`:'')+`<p>${h(made)}</p><small>${h('Folder: '+copy.folder)}</small>`
}
const line=(name,body,actions)=>
  `<li><div class="said"><h4>${h('Backups of '+name+' on this Mac')}</h4>${body}</div><div class="flex wrap">${actions}</div></li>`

/** The lines below the companies: one for each, and one for a copy whose company is signed out. */
export function copyRows(companies,copies){
  const rows=companies.map(company=>{
    const copy=copies.find(c=>c.address===company.address)
    return line(company.name,copy?words(copy):'<p>Once a day the newest backup of that server is copied into a folder you choose. For its owner.</p>',
      copy?(copy.running?act('Look again','copy-look',company.id,company.name):act('Copy now','copy-now',company.id,company.name))+act('Change','copy-set',company.id,company.name)+
        act('Switch off copies','copy-off',company.id,company.name):act('Keep a copy','copy-set',company.id,company.name))
  })
  const signedOut=copies.filter(copy=>!companies.some(c=>c.address===copy.address))
    .map(copy=>line(copy.name,words(copy),act('Switch off copies','copy-off',copy.id,copy.name)))
  const all=[...rows,...signedOut].join('')
  return all?`<ul class="day-lines">${all}</ul>`:''
}

on('copy-set',async id=>{
  const {copy,owner}=await api('company/'+encodeURIComponent(id)+'/copy')
  if(owner===false&&!copy)return dialog('Keep a copy of the backups',
    `<p>Only the owner of that server can keep a copy of its backups.</p><footer class="form-end">${button('Close','dismiss','','quiet')}</footer>`,
    {form:false,width:460,showClose:false})
  dialog('Keep a copy of the backups on this Mac',`<p class="dialog-hint">Once a day this Mac copies the newest backup into the folder and keeps seven. It removes no other file there. A copy can be used on the page Restore from a backup of a new server.</p>
    ${folderField('folder','Folder',copy?.folder||'')}
    ${field('password','Your password on that server','','type="password" required maxlength="200" autocomplete="current-password"')}
    ${field('key','Backup key (not required)','','spellcheck="false" autocomplete="off"')}
    <small>${copy?.hasKey?'Leave it empty to keep the saved key.':'With the key, each copy is opened and checked. Without it, its size and checksum are checked.'}</small>
    ${footer(copy?'Save':'Switch on')}`,{width:520,submit:async values=>{
      await api('company/'+encodeURIComponent(id)+'/copy',{folder:values.folder.trim(),password:values.password,key:values.key.trim()})
      toast('This Mac keeps a copy of the backups')
      changed()
    }})
})
on('copy-look',changed)
on('copy-now',async id=>{
  await api('company/'+encodeURIComponent(id)+'/copy/now',{})
  changed()
})
on('copy-off',async id=>{
  const {told}=await api('company/'+encodeURIComponent(id)+'/copy/off',{})
  changed()
  toast(told?'No more copies. The files in the folder stay.':
    'No more copies here. The server could not be told: stop copies for this Mac there, under Settings, Devices.',!told)
})
