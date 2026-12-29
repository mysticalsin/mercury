// GET /api/events pushes `revision` when something changed and `delta` with the
// words of a reply as the model writes them. Without it the workspace still polls.
import {prose} from './conversation.js'
import {s,afterDraw,all,changed,get} from './state.js'
import {$,$$} from './ui.js'

const replies=new Map(), cut=new Set()
let stream=null, wait=1000, timer=0, frame=0

// Browsers allow six connections per server. A hidden tab holds one only while a reply is being written.
const idle=()=>document.hidden && !running().length
const running=()=>s.ws?all('job').filter(j=>j.status==='running'):[]
export const replying=id=>replies.has(id)
export const liveReply=id=>replies.has(id)?`<div class="bubble response live-reply" aria-live="off">${prose(replies.get(id))}</div>`:''

function show() {
  frame=0
  for(const [id,text] of replies)for(const card of $$('.turn[data-job="'+id+'"]')) {
    const status=$('.thinking',card)
    if(!status)continue
    const log=card.closest('[data-bottom]')
    const bottom=log && log.scrollTop+log.clientHeight>=log.scrollHeight-65
    const reply=$('.live-reply',card)
    if(reply)reply.innerHTML=prose(text)
    else {
      status.insertAdjacentHTML('afterend',liveReply(id))
      $$(':scope>span',status).at(-1).textContent='Replying…'
    }
    if(bottom)log.scrollTop=log.scrollHeight
  }
}
function delta(event) {
  const {workspace,job,thinking,text}=JSON.parse(event.data)
  if(workspace!==s.ws?.id||thinking||!text)return
  // Words sent while the stream was down are gone. Say so until the saved reply arrives.
  replies.set(job,(replies.get(job)||'')+(cut.delete(job)?'… ':'')+text)
  frame ||= requestAnimationFrame(show)
}
function close() {
  clearTimeout(timer)
  timer=0
  stream?.close()
  stream=null
  s.streaming=false
}
function open() {
  if(stream||idle()||s.closed||!window.EventSource)return
  clearTimeout(timer)
  timer=0
  const source=stream=new EventSource('/api/events')
  source.onopen=()=>{
    s.streaming=true
    wait=1000
    for(const job of running())cut.add(job.id)
    changed()
  }
  source.onerror=()=>{
    s.streaming=false
    if(source.readyState!==EventSource.CLOSED)return
    close()
    timer=setTimeout(open,wait)
    wait=Math.min(wait*2,60000)
  }
  // A server names the workspace that changed. Nothing here shows another one.
  source.addEventListener('revision',event=>{
    const of=event?.data && JSON.parse(event.data).workspace
    if(!of||!s.ws||of===s.ws.id)changed()
  })
  source.addEventListener('delta',delta)
  source.addEventListener('talk',event=>window.dispatchEvent(new CustomEvent('talk-state',{detail:JSON.parse(event.data)})))
  source.addEventListener('hover',()=>window.dispatchEvent(new Event('hover-changed')))
}
afterDraw(()=>{
  for(const id of [...replies.keys(),...cut]) {
    const job=get(id)
    if(job && !['queued','running'].includes(job.status)) {
      replies.delete(id)
      cut.delete(id)
    }
  }
  if(idle())close()
  else if(s.ws && !timer)open()
})
document.addEventListener('visibilitychange',()=>{
  if(idle())return close()
  open()
  if(!document.hidden)changed()
})
window.addEventListener('pagehide',close)
