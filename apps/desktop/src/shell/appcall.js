// A call to a connected app, before and after the answer. Every line here is written from the
// stored call by this code, never by the model.
import {s,all,action,get,jobs,mine,needsAction,active} from './state.js'
import {on,h,button,dialog,clock,rev,toast,announce} from './ui.js'
import {date} from './time.js'

const rows=view=>`<dl>${view.map(([label,value])=>`<dt>${h(label)}</dt><dd dir="auto">${h(value)}</dd>`).join('')}</dl>`
const asSent=text=>`<details class="as-sent"><summary>Arguments as sent</summary><pre tabindex="0" dir="auto">${h(text)}</pre></details>`

// An email, a post or an issue the way it arrives, with the raw arguments one press away.
export function proposed(view,text) {
  return `<div class="laid" data-proposed tabindex="0" aria-label="Proposed contents">${rows(view)}</div>${asSent(text)}`
}
const when=at=>date(at,{month:'short',day:'numeric'})+', '+clock(at)
// "Ran" and "Allow once" say nothing by themselves, so the tool is named.
const short=name=>name.split('__').pop()
const did=x=>x.done==='Ran'?'Ran '+short(x.tool):x.done
function sentLine(j,x,i) {
  const said=x.state==='done'?`${did(x)} in ${x.to}`:
    x.state==='failed'?`${x.to} answered with an error: ${x.done==='Ran'?short(x.tool)+' may not have run':did(x)+' may not have happened'}. Check there before doing it again`:
    active(j)?`Waiting for ${x.to} to answer`:`Outcome unknown. Check ${x.to} before doing it again`
  return `<div class="outcome flex wrap"><span>${h(said)} · ${when(x.at)}</span>
    ${button('Show what was sent','show-sent',j.id+'|'+i,'link')}</div>`
}
const WHY={no:'you said no',stopped:'it was stopped',failed:'it did not work',replaced:'you asked for something else',
  limit:'a fixed limit refused it',repeat:'an earlier attempt had already sent it'}

export function outcomeLines(j) {
  const sent=j.sent||[]
  // A press on a website is never answered with an error: it is only not known to have arrived.
  const unsure=x=>x.tool==='web_press'?`may already have reached ${h(x.to)}`:`got an error from ${h(x.to)}`
  const before=(j.priorSent||[]).map(x=>`<div class="outcome">${x.uncertain?
    `An earlier attempt ${unsure(x)}, so this asks again. Check there first: ${h(did(x))}`:
    `Sent by an earlier attempt, so left out here: ${h(did(x))} in ${h(x.to)}`} · ${when(x.at)}</div>`)
  const undone=(j.undone||[]).map(u=>`<div class="outcome">Not done: ${h(u.name)}, because ${h(WHY[u.why]||u.why)}.</div>`)
  const kept=['failed','cancelled','denied'].includes(j.status)&&mine(j)&&sent.some(x=>x.state!=='failed')
  return before.join('')+sent.map((x,i)=>sentLine(j,x,i)).join('')+undone.join('')+
    (kept?'<small>Retry does not repeat what already went out.</small>':'')+
    (j.maybeRunning?'<small role="status">Stopped here. The model may still be finishing on its side.</small>':'')
}
on('show-sent',key=>{
  const [id,index]=key.split('|'),x=get(id)?.sent?.[index]
  if(!x)return
  dialog('What was sent',`<p class="muted">${h(x.to)} · ${h(short(x.tool))} · ${when(x.at)}</p>
    <div class="laid">${rows(x.view)}</div>${asSent(x.raw)}`,{form:false,width:600})
})

// The queued message behind a request that waits in the same chat.
export function heldLine(j) {
  if(j.status!=='queued'||!mine(j))return ''
  const first=jobs(j.thread).find(x=>x.id!==j.id&&x.status==='waiting'&&x.wait==='approval'&&needsAction(x))
  if(!first)return ''
  return `<div class="held flex wrap" role="status"><span>Held until you answer the request above.</span>
    ${button('Decline and send now','decline-and-send',first.id+'|'+first.version,'btn')}</div>`
}
on('decline-and-send',async key=>{
  const [id,version]=key.split('|'),job=get(id)
  if(job?.status!=='waiting'||job.version!==Number(version))return toast('This request changed. Review the latest card.',true)
  await action('job.respond',{...rev(job),choice:'deny'})
  announce('Declined. Your message goes now.')
})

// What the person allowed ahead of time for this agent, here or everywhere.
const standing=(agent,thread)=>all('allowance').filter(a=>a.app&&a.owner===s.ws.actor&&a.agent===agent&&
  (a.lasts==='agent'||a.thread===thread))
export function standingList(agent,thread) {
  const list=standing(agent,thread)
  if(!list.length)return '<p>Each change waits for your answer. Sending, paying and deleting always do.</p>'
  return `<p>These changes run without asking. Sending, paying and deleting always ask.</p>${list.map(a=>`<div class="line">
    <span class="fill"><strong>${h(a.label)}</strong><small>${a.lasts==='chat'?'In this chat, until something else is read. The app’s answers to this change do not end it':'For this agent, in any of your chats'} · since ${when(a.created)}</small></span>
    ${button('<i></i>','end-allowance',a.id,'switch',`role="switch" aria-checked="true" aria-label="Allow ${h(a.label)}"`)}</div>`).join('')}`
}
export const hasStanding=(agent,thread)=>standing(agent,thread).length>0
on('end-allowance',async(id,el)=>{
  await action('allowance.remove',{id})
  el.closest('.line')?.remove()
  announce('It will ask again.')
})
on('allowed-here',id=>{
  const thread=get(id),target=get(thread.target),agent=target.kind==='room'?target.lead:target.id
  dialog('Allowed in this chat',standingList(agent,id),{form:false,width:480})
})
