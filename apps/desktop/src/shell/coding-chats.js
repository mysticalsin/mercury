// The chats of coding assistants on this Mac. Mercury looks at their number first, asks, and only
// then reads, on this Mac. `offerCodingChats` opens the whole thing from anywhere, setup included.
import * as mac from '../native.ts'
import {s,draw,refresh} from './state.js'
import {api} from './api.js'
import {paused} from './notifications.js'
import {$,$$,button,checkbox,dialog,h,on,toast} from './ui.js'

const ask=(route,data)=>api('coding-chats'+(route?'/'+route:''),data)
let view={state:'idle'},seen=null,timer=0

const size=bytes=>bytes<1e6?Math.max(1,Math.round(bytes/1e3))+' KB':Math.round(bytes/1e6)+' MB'
const left=seconds=>seconds<90?seconds+' seconds left':Math.round(seconds/60)+' minutes left'
export const codingReading=()=>view.state==='reading'
export function codingStatus(){
  const share=view.total?Math.round(100*view.done/view.total)+'%':''
  return view.state==='reading'?'Reading your coding chats '+share:''
}
function content(){
  if(view.state==='reading'||view.state==='stopped'){
    const stopped=view.state==='stopped'
    return `<div role="status" aria-live="polite"><b>${h(view.step)}</b>
        <p>${view.done} of ${view.total} chats${view.left?' · about '+left(view.left):''}</p></div>
      <progress aria-label="Reading coding chats" value="${view.done}" max="${view.total}"></progress>
      <div class="flex end">${button('Forget what was read','coding-discard','','quiet')}
        ${stopped?button('Resume','coding-resume','','primary'):
          button('Stop','coding-stop','','quiet')+button('Run in background','dismiss','','btn')}</div>`
  }
  if(view.state==='ready'){
    const how=view.by==='words'?'by the words in your messages, without a model':'by '+h(view.by)+' on this Mac'
    return `<p class="dialog-hint">Grouped ${how}. Only the descriptions you keep are stored. The chats are not.</p>
      ${view.jobs.length?view.jobs.map((job,i)=>`<div class="card stack">
        ${checkbox('job',`<b>${h(job.title)}</b>`,job.picked,String(i))}
        <p>${h(job.job)}</p><small>${h(job.reason)}</small></div>`).join(''):
        '<p>No job came back in three different chats or more.</p>'}
      <div class="flex end">${button('Discard','coding-discard','','quiet')}
        ${view.jobs.length?button('Hire selected','coding-hire','','primary'):''}</div>`
  }
  if(!seen)return '<p role="status">Looking for chat folders…</p>'
  if(!seen.tools.length)return `<p>No chats of coding assistants were found. Mercury looks in ~/.claude/projects and ~/.codex/sessions.</p>
    <div class="flex end">${button('Close','dismiss','','quiet')}</div>`
  return `<p>Found on this Mac, by file names, sizes and dates only. No file has been opened.</p>
    ${seen.tools.map(tool=>`<div class="line"><span>${h(tool.name)} <code>${h(tool.folder)}</code></span><small>${tool.chats} chats</small></div>`).join('')}
    ${seen.chats?`<p><b>Read your own messages in ${seen.chats} chats of the last ${seen.days} days (${size(seen.bytes)})?</b></p>
      <p class="dialog-hint">It happens on this Mac. Code, paths, addresses and anything like a secret are dropped as they are read. No model outside this Mac is asked.</p>
      <div class="flex end">${button('Not now','dismiss','','quiet')}${button('Read them','coding-read','','primary')}</div>`:
      `<p>None is from the last ${seen.days} days.</p><div class="flex end">${button('Close','dismiss','','quiet')}</div>`}`
}
function render(){
  const box=$('#dialog[open] .coding-body')
  if(!box)return
  // A redraw while reading must not undo what the person ticked.
  if(view.state==='ready'&&box.dataset.ready)return
  box.dataset.ready=view.state==='ready'?'1':''
  box.innerHTML=content()
}
function take(next){
  const before=view.state
  view=next
  render()
  // The working list and the menu bar follow.
  draw()
  if(before==='reading'&&view.state==='ready'&&(document.hidden||!$('.coding-body'))){
    toast('Agent suggestions from your coding chats are ready.')
    if(!paused())mac.notify({id:'codingchats',title:'Suggestions are ready',body:'Mercury finished reading your coding chats.'})
  }
  follow()
}
// Asked only while something is being read. A hidden window asks rarely, to say when it is done.
function follow(){
  clearTimeout(timer)
  if(view.state!=='reading')return
  timer=setTimeout(async()=>{
    try{take(await ask())}catch{follow()}
  },document.hidden?10000:1500)
}
/** How many chats could be read, by file names, sizes and dates only. */
export const lookForCodingChats=()=>ask('look')
export async function offerCodingChats(){
  seen=null
  dialog('Chats of coding assistants','<div class="coding-body stack"></div>',{width:548,form:false})
  render()
  const [now,found]=await Promise.all([ask(),ask('look')])
  seen=found
  take(now)
}
on('coding-chats',offerCodingChats)
on('coding-read',async()=>take(await ask('read',{yes:true})))
on('coding-stop',async()=>take(await ask('stop',{})))
on('coding-resume',async()=>take(await ask('resume',{})))
on('coding-discard',async()=>{
  seen=await ask('look')
  take(await ask('discard',{}))
})
on('coding-hire',async()=>{
  const keep=$$('.coding-body input[name="job"]:checked').map(input=>Number(input.value))
  if(!keep.length)return toast('Tick at least one job.',true)
  const {agents}=await api('w/'+s.ws.id+'/coding-chats/hire',{keep})
  view={state:'idle'}
  await refresh()
  dialog('Hired',`<p>${agents.length===1?'One agent':agents.length+' agents'} hired, private and set to ask you first. Their tools are the usual ones for a new agent.</p>
    <div class="flex end">${button('Done','dismiss','','quiet')}${button('Open the first','agent',agents[0],'primary')}</div>`,{form:false})
})
