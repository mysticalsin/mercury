// Folders kept the same on this Mac and a company's server: one place that says what is in step,
// since when, and what waits for you.
import {api} from './api.js'
import {block,setting} from './settings-ui.js'
import {$,button,clock,confirmAction,date,dialog,h,on,toast} from './ui.js'

let company='',page=null,pollTimer=0

const address=(more='')=>'company/'+encodeURIComponent(company)+'/step'+more
const when=stamp=>date(Date.parse(stamp))+' at '+clock(Date.parse(stamp))
const names=list=>list.slice(0,10).map(h).join(', ')+(list.length>10?` and ${list.length-10} more`:'')
const every=list=>names(list)+(list.length>10?`<details><summary>Show all ${list.length}</summary>${list.map(h).join(', ')}</details>`:'')

function stopPolling() {
  if(pollTimer){clearTimeout(pollTimer);pollTimer=0}
}

function schedulePoll() {
  stopPolling()
  if(!page?.folders?.some(f=>f.running||f.progress))return
  const activeCompany=company
  pollTimer=setTimeout(async()=>{
    pollTimer=0
    if(company!==activeCompany||!$('#dialog[open]'))return
    try{
      page=await api(address())
      if(company===activeCompany&&$('#dialog[open]'))draw()
    }catch{}
  },600)
}

function status(folder) {
  if(folder.progress){
    const {done=0,total=0}=folder.progress
    return total>0?`Sending, ${done} of ${total}`:'Sending…'
  }
  if(folder.running)return 'Sending…'
  if(folder.problem)return folder.problem
  const {here,there,locked=[]}=folder.waiting
  if(here.length||there.length||locked.length)return 'Waiting for your answer'
  if(folder.since)return 'In step since '+when(folder.since)
  if(folder.last)return 'Not in step yet. Last tried '+when(folder.last)
  return 'Not tried yet'
}

/** The deletions that wait, for one side. */
const waits=(folder,list,where)=>list.length?
  `<p role="alert">${list.length} files would be deleted ${h(where)}: ${every(list)}</p>`:''
/** Open files that a lock made on another computer would take. */
const lockedElsewhere=list=>list.length?
  `<p role="alert">Locked on another computer and still open on this Mac, where agents can read them until you answer: ${every(list)}. Delete them removes the open copies for good. Keep them leaves them on this Mac and sends nothing of them.</p>`:''

function chosen(folder) {
  const {here,there,locked=[]}=folder.waiting
  const skipped=Object.entries(folder.skipped)
  return setting(folder.folder,status(folder),button('Stop','step-stop',folder.folder,'quiet',`aria-label="Stop keeping ${h(folder.folder)} in step"`))+
    (here.length||there.length||locked.length?`<div class="setting-row"><div class="fill">${waits(folder,here,'on this Mac')}${waits(folder,there,'on '+page.name)}${lockedElsewhere(locked)}</div>
      <div class="flex">${button('Delete them','step-delete',folder.folder,'btn')}${button('Keep them','step-bring',folder.folder,'quiet')}</div></div>`:'')+
    (folder.copies.length?`<p class="dialog-hint">Both sides had changed, so your copy is saved beside the other: ${names(folder.copies)}</p>`:'')+
    (folder.stays.length?`<p class="dialog-hint">Held on this Mac, because a note was locked elsewhere and these may hold its words in the open:</p>`:'')+
    folder.stays.map(path=>setting(path,'',button('Send again','step-send',JSON.stringify([folder.folder,path]),'quiet',`aria-label="Send ${h(path)} again"`))).join('')+
    skipped.slice(0,10).map(([path,why])=>`<p class="dialog-hint">Left as it is: ${h(path)}. ${h(why)}</p>`).join('')
}

function draw() {
  const taken=new Set(page.folders.map(f=>f.folder))
  const free=[...new Set([...page.here,...page.there])].filter(folder=>!taken.has(folder)).sort()
  const options=list=>list.map(value=>`<option value="${h(value)}"></option>`).join('')
  const folders=page.folders.map(chosen).join('')
  const kept=page.keep.map(path=>setting(path,'Stays on this Mac. What is on the server already stays there as it is.',
    button('Remove','step-unkeep',path,'quiet',`aria-label="Send ${h(path)} again"`))).join('')
  const busy=page.folders.some(f=>f.running||f.progress)
  dialog('Notes in step with '+page.name,`<p class="dialog-hint">A folder you choose here is kept the same on this Mac, on ${h(page.name)} and on your other Macs that choose it. Nothing is sent for a folder until you choose it. Locked notes travel locked. When a note is locked on another computer, this Mac asks before it removes the open copy here.</p>
    ${folders?block('Kept in step',folders):''}
    ${page.there_problem?`<p class="dialog-hint">The folders on ${h(page.name)} are not listed: ${h(page.there_problem)}</p>`:''}
    <div class="flex"><label class="field fill">Folder to keep in step<input name="folder" list="step-folders" autocomplete="off" spellcheck="false"></label>
      <datalist id="step-folders">${options(free)}</datalist>${button('Keep in step…','step-choose','','btn')}</div>
    ${page.folders.length?`${kept?block('Kept on this Mac',kept):''}
    <div class="flex"><label class="field fill">Note or folder to keep on this Mac<input name="keep" list="step-keepable" autocomplete="off" spellcheck="false"></label>
      <datalist id="step-keepable">${options(page.keepable)}</datalist>${button('Keep on this Mac','step-keep','','btn')}</div>`:''}
    <div class="form-end">${button('Close','dismiss','','quiet')}${page.folders.length?button(busy?'Checking…':'Check now','step-now','','primary',busy?'disabled':''):''}</div>`,
    {form:false,width:600})
  $('#dialog')?.addEventListener('close',stopPolling,{once:true})
  schedulePoll()
}

/** Sends one change and shows the page as it is then. */
async function send(more,body) {
  stopPolling()
  page=await api(address(more),body)
  draw()
}

on('in-step',async id=>{
  stopPolling()
  company=id
  page=await api(address())
  draw()
})
on('step-choose',()=>{
  const folder=$('#dialog [name=folder]').value.trim()
  if(!folder)return toast('Choose a folder first.',true)
  confirmAction('Keep “'+folder+'” in step?',
    'Its files are sent to '+page.name+' and kept the same from now on: a change or a deletion on one side happens on the other. Deleted files go to the trash. You can stop at any time.',
    'Keep in step',()=>send('',{folder,on:true,background:true}))
})
on('step-stop',folder=>confirmAction('Stop keeping “'+folder+'” in step?',
  'Nothing is deleted. This Mac and '+page.name+' keep the files they have now.','Stop',()=>send('',{folder,on:false})))
/** What the page shows as waiting: an answer covers that and nothing that came after. */
const shownFor=folder=>page.folders.find(f=>f.folder===folder).waiting
on('step-delete',folder=>{
  const waiting=shownFor(folder)
  const sides=[[waiting.here,'on this Mac'],[waiting.there,'on '+page.name]].filter(([list])=>list.length)
  const locked=waiting.locked||[]
  const moved=sides.length?`This deletes ${sides.map(([list,where])=>`${list.length} files ${where}`).join(' and ')}. They are moved to the trash and can be brought back from there.`:''
  const gone=locked.length?`The open copy of what was locked elsewhere (${locked.length}) is removed from this Mac for good. Only the locked note stays, and it opens with its passphrase.`:''
  confirmAction('Delete these files?',[moved,gone].filter(Boolean).join(' '),
    'Delete them',()=>send('/answer',{folder,delete:true,waiting}),true)
})
on('step-bring',folder=>send('/answer',{folder,delete:false,waiting:shownFor(folder)}))
on('step-send',key=>{
  const [folder,path]=JSON.parse(key)
  confirmAction('Send “'+path+'” again?',
    'A note was locked on another computer. If these are its words, sending them puts them on '+page.name+' in the open.',
    'Send it',()=>send('/send',{folder,path}))
})
on('step-keep',()=>{
  const path=$('#dialog [name=keep]').value.trim()
  if(!path)return toast('Choose a note or a folder first.',true)
  return send('/keep',{path,on:true})
})
on('step-unkeep',path=>send('/keep',{path,on:false}))
on('step-now',()=>send('/now',{background:true}))
