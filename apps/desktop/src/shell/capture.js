// Quick capture, in the small window over the app a person is using: words, a link, a picture, a file
// or speech, kept without asking where it goes.
import * as mac from '../native.ts'
import {api} from './api.js'
import {s,afterDraw,draw} from './state.js'
import {$,on,h,ib,button,toast,guard} from './ui.js'
import {listen} from '../mercury/audio.ts'
import {speechSetup} from './speech.js'
import {offered} from '../place.ts'

let words='',folder='',said='',ear=null,busy=false,held=false

/** Opens capture with these words added to what is there. Nothing is saved until Save is pressed. */
export function startCapture(text='') {
  s.capture=true
  said=''
  if(text)words=words?words.replace(/\s*$/,'\n')+text:text
  draw()
  setTimeout(()=>$('[data-focus="capture-words"]')?.focus())
}

export function capturePanel() {
  return `<section class="ask capture" aria-label="Capture">
    <header><strong class="clip fill">Capture</strong>${ib('X','Close','capture-close','','',16)}</header>
    <textarea data-focus="capture-words" aria-label="What to keep" rows="5" placeholder="Write, paste or drop anything">${h(words)}</textarea>
    <input data-focus="capture-folder" aria-label="Folder" placeholder="Inbox" value="${h(folder)}">
    <div class="ask-capture flex">${button('Save','capture-save','','primary',busy?'disabled':'')}
      ${button('Add a file','capture-file','','quiet')}
      ${offered('dictation')?button(ear?'Stop dictation':'Dictate','capture-voice','','quiet',`aria-pressed="${!!ear}"`):''}</div>
    <p class="capture-said" role="status">${h(said)}</p></section>`
}

/** The window stays while there is something in it that is not saved. */
function hold() {
  const wanted=!!words.trim()||busy
  if(wanted===held)return
  held=wanted
  guard(mac.keepOpen)(wanted)
}
const link=text=>/^https?:\/\/\S+$/i.test(text)

/** Keeps words, or the link they are. Answers what Mercury says it did. */
export async function keepText(text,folder) {
  if(!link(text))return (await api('capture',{text,folder})).message
  const saved=await api('capture/link',{url:text,folder})
  if(saved.page.read)return saved.message
  if(!saved.page.ask)return saved.message+' '+saved.page.why
  // The link is kept already. Saying yes to the question reads its page too.
  const page=await api('capture/page',{id:saved.note.id}).catch(error=>({why:error.message}))
  return page.read?saved.message:saved.message+' '+page.why
}

async function keep(work) {
  if(busy)return
  busy=true
  said='Saving…'
  draw()
  try{said=await work()}
  catch(error){said=error.message}
  finally{busy=false;hold();draw()}
}

async function save() {
  const text=words.trim()
  if(!text){said='There is nothing to save yet.';return draw()}
  await keep(async()=>{
    const message=await keepText(text,folder)
    // Reading a link's page takes a moment. What was written meanwhile stays.
    if(words.trim()===text)words=''
    return message
  })
}

const base64=file=>new Promise((done,failed)=>{
  const reader=new FileReader()
  reader.onload=()=>done(reader.result.slice(reader.result.indexOf(',')+1))
  reader.onerror=()=>failed(new Error('This file could not be read.'))
  reader.readAsDataURL(file)
})

/** Keeps one file or picture. Answers what became of it, as the server tells it. */
export async function sendFile(file,folder) {
  if(file.size>25*1024*1024) {
    const why=file.name+' is larger than 25 MB and was not saved.'
    return {message:why,notes:[],already:0,refused:[why]}
  }
  const name=file.name||'Pasted picture.png'
  return api('capture',{name,contentBase64:await base64(file),folder})
}
/** Keeps one file or picture. Answers what Mercury says it did. */
export const keepFile=async(file,folder)=>(await sendFile(file,folder)).message

async function saveFiles(files) {
  if(!files.length)return
  await keep(async()=>{
    const messages=[]
    for(const file of files)messages.push(await keepFile(file,folder))
    return [...new Set(messages)].join(' ')
  })
}

function quiet() {
  const current=ear
  ear=null
  return current?.session?.stop()
}
on('capture-voice',async()=>{
  if(ear){await quiet();return draw()}
  const current=ear={}
  held=true
  await mac.keepOpen(true)
  draw()
  const lost=error=>{if(ear===current){ear=null;draw()}toast(error.message,true)}
  try{current.session=await listen(heard=>{
    words=words?words.replace(/\s*$/,' ')+heard:heard
    const box=$('[data-focus="capture-words"]')
    if(box)box.value=words
  },lost)}
  catch(error){return lost(error)}
  if(!current.session){ear=null;draw();return speechSetup()}
  if(ear!==current)current.session.cancel()
})
on('capture-save',async()=>{await quiet();return save()})
on('capture-file',async()=>{
  await mac.keepOpen(true)
  held=true
  const input=document.createElement('input')
  input.type='file'
  input.multiple=true
  input.oncancel=guard(()=>{
    held=!!words.trim()||busy
    return mac.keepOpen(held)
  })
  input.onchange=guard(async()=>{
    await saveFiles([...input.files])
    held=!!words.trim()
    await mac.keepOpen(held)
  })
  input.click()
})
on('capture-close',async()=>{
  await quiet()
  s.capture=false
  words=said=folder=''
  held=false
  await mac.keepOpen(false)
  await mac.letGo()
})

if(mac.view==='ask') {
  document.addEventListener('input',event=>{
    const name=event.target.dataset?.focus
    if(name==='capture-words'){words=event.target.value;hold()}
    else if(name==='capture-folder')folder=event.target.value
  })
  const take=(event,data)=>{
    if(!s.capture||!data?.files?.length)return
    event.preventDefault()
    guard(saveFiles)([...data.files])
  }
  document.addEventListener('paste',event=>take(event,event.clipboardData))
  document.addEventListener('drop',event=>take(event,event.dataTransfer))
  document.addEventListener('dragover',event=>{if(s.capture)event.preventDefault()})
  afterDraw(()=>{if(ear&&!s.capture)quiet()})
}
