// Bringing an old second brain along: a list of what will come, then the import, and one Undo.
import {api} from './api.js'
import {refresh} from './state.js'
import {$,on,h,button,dialog,toast,guard} from './ui.js'

const MOST=100*1024*1024
let chosen=null

const base64=file=>new Promise((done,failed)=>{
  const reader=new FileReader()
  reader.onload=()=>done(reader.result.slice(reader.result.indexOf(',')+1))
  reader.onerror=()=>failed(new Error(file.name+' could not be read.'))
  reader.readAsDataURL(file)
})
const notes=count=>count===1?'1 note':count+' notes'
const list=lines=>lines.length?`<ul>${lines.map(line=>`<li>${h(line)}</li>`).join('')}</ul>`:''
const box=()=>$('#dialog[open] .old-brain')
const show=html=>{const at=box();if(at)at.innerHTML=html}

/** Earlier imports, each of which can still be undone. */
async function earlier() {
  const {runs}=await api('import')
  const rows=runs.map(run=>`<div class="line"><span>${h(run.kind)}, ${h(new Date(run.at).toLocaleDateString())}: ${notes(run.count)}</span>
    ${button('Undo','old-brain-undo',run.id,'quiet')}</div>`).join('')
  const at=$('#dialog[open] .old-brain-earlier')
  if(at)at.innerHTML=rows?'<h4>Brought in before</h4>'+rows:''
}

on('old-brain',async()=>{
  chosen=null
  dialog('Bring your old brain along',`<p class="dialog-hint">Choose an export of ChatGPT or Claude, a Notion ZIP, an Evernote .enex file, or a folder of Markdown. You can also choose WhatsApp chats (.txt or .zip), podcast subscriptions (.opml or .xml), or posts from X, Facebook, Instagram or Mastodon (.json or .zip). WhatsApp lists media by name. Social posts are text only. Mercury lists what will come before anything is saved.</p>
    <div class="flex">${button('Choose files','old-brain-pick','files','btn')}${button('Choose a folder','old-brain-pick','folder','btn')}</div>
    <div class="old-brain" role="status"></div><div class="old-brain-earlier"></div>`,{form:false,width:520})
  await earlier()
})

on('old-brain-pick',what=>{
  const input=document.createElement('input')
  input.type='file'
  input.multiple=true
  if(what==='folder')input.webkitdirectory=true
  input.onchange=guard(()=>preview([...input.files]))
  input.click()
})

async function preview(picked) {
  chosen=null
  if(!picked.length)return
  if(picked.reduce((sum,file)=>sum+file.size,0)>MOST)return show('<p>This is larger than 100 MB. Bring it in smaller parts.</p>')
  show('<p>Reading…</p>')
  try{
    const files=[]
    for(const file of picked)files.push({path:file.webkitRelativePath||file.name,contentBase64:await base64(file)})
    const found=await api('import/preview',{files})
    chosen=files
    const more=found.newCount-found.titles.length
    show(`<h4>From ${h(found.kind)}</h4>
      <p>${notes(found.newCount)} will come. ${found.alreadyCount?notes(found.alreadyCount)+' already here.':''}</p>
      ${list(found.titles)}${more>0?`<small>and ${more} more</small>`:''}${list(found.skipped)}
      ${found.media?.length?`<h4>Media names only</h4>${list(found.media)}`:''}
      ${button('Import','old-brain-run','','primary',found.newCount?'':'disabled')}`)
  }catch(error){show(`<p>${h(error.message)}</p>`)}
}

on('old-brain-run',async()=>{
  const files=chosen
  if(!files)return
  chosen=null
  show('<p>Importing…</p>')
  try{
    const done=await api('import/run',{files})
    show(`<p>${notes(done.added)} brought in, and searchable.</p>${list(done.skipped)}
      ${done.added?button('Undo this import','old-brain-undo',done.id,'btn'):''}`)
    await earlier()
    await refresh()
  }catch(error){show(`<p>${h(error.message)}</p>`)}
})

on('old-brain-undo',async id=>{
  const undone=await api('import/undo',{id})
  const kept=undone.kept?` ${notes(undone.kept)} you changed since stayed.`:''
  show(`<p>Undone: ${notes(undone.removed)} removed.${kept}</p>`)
  toast('The import was undone.')
  await earlier()
  await refresh()
})
