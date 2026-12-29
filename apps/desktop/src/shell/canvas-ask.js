// A question on the Canvas, sent through Mercury's own chat and answered in place.
import {s,action,get,lead,mainThread,draw,asleep} from './state.js'
import {$,on,guard,fire,h,button,disabled} from './ui.js'
import {prose} from './conversation.js'
import {sleepText} from './sleeping.js'
import {inLine} from '../place.ts'

function answer(job){
  const state=asleep(job)?sleepText(job):({queued:inLine(),running:'Working',
    waiting:'Waiting for you. Open the chat to answer.'})[job.status]
  return `<div class="bubble sent">${h(job.prompt)}</div>`+(state?`<small role="status">${h(state)}</small>`:
    job.result?`<div class="bubble response">${prose(job.result)}</div>`:`<small>${h(job.status)}</small>`)
}
export function askWidget(title){
  const job=get(s.filters.ask)
  return title('Ask',job?button('Open chat','job',job.id,'quiet'):'')+`<div class="tickets canvas-ask" data-scroll="tickets-Ask">
    <div class="flex"><input class="fill" data-canvas-ask data-focus="canvas-ask" aria-label="Ask Mercury" placeholder="Ask Mercury"
      maxlength="12000" value="${h(s.filters.askText||'')}">${button('Ask','canvas-ask','','primary',disabled(s.filters.asking))}</div>
    ${job?answer(job):''}</div>`
}
on('canvas-ask',async()=>{
  const prompt=(s.filters.askText||'').trim(),wid=s.ws.id
  if(!prompt||s.filters.asking)return $('[data-canvas-ask]')?.focus()
  s.filters.asking=true
  try{
    const job=await action('job.send',{thread:mainThread(lead().id).id,prompt},{nonce:crypto.randomUUID()})
    if(s.ws?.id!==wid)return
    s.filters.ask=job.id
    s.filters.askText=''
  }finally{
    s.filters.asking=false
    draw()
  }
})
document.addEventListener('input',event=>{
  if(event.target.matches('[data-canvas-ask]'))s.filters.askText=event.target.value
})
document.addEventListener('keydown',event=>{
  if(event.key!=='Enter'||event.isComposing||!event.target.matches('[data-canvas-ask]'))return
  event.preventDefault()
  guard(fire)('canvas-ask')
})
