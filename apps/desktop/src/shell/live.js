// GET /api/events pushes `revision` when something changed and `delta` with the
// words of a reply as the model writes them. Without it the workspace still polls.
import {prose} from './conversation.js'
import {s,afterDraw,changed,get} from './state.js'
import {$,$$} from './ui.js'

const replies=new Map()
let stream=null, wait=1000, timer=0, frame=0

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
  replies.set(job,(replies.get(job)||'')+text)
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
  if(stream||document.hidden||s.closed||!window.EventSource)return
  clearTimeout(timer)
  timer=0
  const source=stream=new EventSource('/api/events')
  source.onopen=()=>{
    s.streaming=true
    wait=1000
    // Words sent while the stream was down are gone. The saved reply has them.
    replies.clear()
    changed()
  }
  source.onerror=()=>{
    s.streaming=false
    if(source.readyState!==EventSource.CLOSED)return
    close()
    timer=setTimeout(open,wait)
    wait=Math.min(wait*2,60000)
  }
  source.addEventListener('revision',changed)
  source.addEventListener('delta',delta)
}
afterDraw(()=>{
  for(const id of replies.keys()) {
    const job=get(id)
    if(job && !['queued','running'].includes(job.status))replies.delete(id)
  }
  if(s.ws && !timer)open()
})
// Browsers allow six connections per server. A hidden tab must not hold one.
document.addEventListener('visibilitychange',()=>document.hidden?close():open())
window.addEventListener('pagehide',close)
