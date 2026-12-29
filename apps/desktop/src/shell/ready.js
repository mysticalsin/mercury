// "Are we ready?": the server's answer in four parts, shown under the question in the chat with the
// lead, and from a room's page or a record's page. Every line opens where it comes from, and a line
// that is done opens its proof. Nothing is sent or changed from here.
import {s,get,all,action,mine,draw} from './state.js'
import {$,h,on,fire,button,dialog,dismiss,toast} from './ui.js'
import {ticket} from './attention.js'
import {dayWords} from './time.js'

const zone=()=>s.ws.personal.zone==='Automatic'?Intl.DateTimeFormat().resolvedOptions().timeZone:s.ws.personal.zone

const opens={
  board:line=>['board',line.source],
  roomTask:line=>['room-task',line.source],
  note:line=>['go','mind/notes/open:'+encodeURIComponent(line.source)],
  meeting:line=>['go','mind/meetings/open:'+encodeURIComponent(line.source)],
  task:()=>['go','mind/tasks'],
  todo:line=>['task-chat',line.source],
  knowledge:line=>['knowledge',line.source],
  job:line=>['job',line.source],
}
const go=(label,cmd,key,cls,about)=>button(label,'ready-go',cmd+'|'+key,cls,`aria-label="${h(about)}"`)

function proof(line){
  const p=line.proof
  if(!p)return ''
  const about=`Proof of ${line.text}: ${p.name}`
  if(/^https?:\/\//.test(p.ref))return `<a class="btn" href="${h(p.ref)}" target="_blank" rel="noopener noreferrer" aria-label="${h(about)}">${h(p.name)}</a>`
  if(p.kind==='file'&&p.ref)return go(h(p.name),'preview',p.ref,'btn',about)
  // A written result opens the run that wrote it, not the board it is listed on.
  const [cmd,key]=p.kind==='answer'&&p.ref?['job',p.ref]:opens[line.store](line)
  return go(h(p.name),cmd,key,'btn',about)
}
function row(line,open){
  const [cmd,key]=opens[line.store](line)
  const about=[line.reason,open?line.who||'nobody':line.who,line.date?dayWords(line.date):open?'no date':'']
  return `<li><div class="said"><span>${h(line.text)}</span><div class="flex wrap">
      ${go(h(line.sourceTitle||'Source'),cmd,key,'link','Open the source: '+line.text)}
      <small>${h(about.filter(Boolean).join(' · '))}</small></div></div>
    ${line.proof?`<div class="flex wrap">${proof(line)}</div>`:''}</li>`
}
const list=(lines,count,open)=>`<ul class="day-lines">${lines.map(line=>row(line,open)).join('')}</ul>
  ${count>lines.length?`<p class="upkeep-empty">${count-lines.length} more are not listed here.</p>`:''}`
const part=(title,a,name,open=false)=>a.counts[name]?`<section class="brain-slot"><div class="line"><h3>${title}</h3><small>${a.counts[name]}</small></div>
  ${list(a[name],a.counts[name],open)}</section>`:''

function taken(a){
  const names=a.taken.map(t=>`${t.kind==='room'?'the room ':''}${t.name}`)
  if(a.words.length)names.push('the words '+a.words.join(', '))
  if(a.until)names.push('due by '+dayWords(a.until))
  return names.length?`<p class="dialog-hint">Looked at ${h(names.join(' and '))}.</p>`:''
}

/** One answer as the server gave it. `id` is the run it is shown under. */
export function readyAnswer(a,id=''){
  const cards=a.cards.map(card=>get(card)).filter(Boolean)
  return `<h3>${h(a.sentence)}</h3>${taken(a)}
    ${a.others.length?`<div class="flex wrap"><small>Also matching:</small>${a.others.map(o=>button(h(o.name),'ready-open',o.id,'quiet',`aria-label="${h('Ask about '+o.name)}"`)).join('')}</div>`:''}
    ${part('Blocked',a,'blocked')}${part('Open',a,'open',true)}
    ${cards.length?`<section class="brain-slot"><h3>To decide</h3><ul class="day-lines">${cards.map(card=>`<li>${ticket(card)}</li>`).join('')}</ul>
      ${a.moreCards?`<p>${button(`${a.moreCards} more in Needs you`,'ready-go','go|canvas','link')}</p>`:''}</section>`:''}
    ${part('Done',a,'done')}
    ${a.counts.ticked?`<details data-ready-ticked="${h(id)}"${openTicked.has(id)?' open':''}><summary data-focus="ready-ticked-${h(id)}">Ticked, nobody checked: ${a.counts.ticked}</summary>${list(a.ticked,a.counts.ticked)}</details>`:''}
    ${a.empty?`<p class="upkeep-empty">${h(a.lookedThrough)}</p>`:''}`
}

// The answer under a run of the lead. Only the question is kept with the run: the answer is read
// again when the workspace moved, when the person changed pages and when the window is come back
// to, so that nothing old or locked stays on screen. By itself only the latest one of a thread is
// read; an earlier one when the person asks for it.
const held=new Map()
const reading=new Set()
const pressed=new Set()
const openTicked=new Set()
// Moves where the workspace's own revision does not: a note can be locked or ticked without it.
let era=0
const stampNow=()=>[era,s.ws.id,s.ws.revision].join('|')
// One read of a card at a time. What moved meanwhile is read by the draw that follows.
async function read(id,question){
  if(reading.has(id))return
  reading.add(id)
  const stamp=stampNow(),asked=era
  let next
  try{next={answer:await action('ready.read',{...question,zone:zone()},{reload:false})}}
  catch(error){next={error:error.message}}
  reading.delete(id)
  if(asked===era)held.set(id,{...next,stamp})
  draw()
}
const earlier=j=>all('job').some(o=>o.thread===j.thread&&o.ready&&mine(o)&&o.created>j.created)
const card=(j,body)=>`<section class="card ready-card" aria-label="Are we ready?" data-ready="${h(j.id)}">${body}</section>`
export function readyCard(j){
  if(!j.ready||!mine(j))return ''
  if(earlier(j)&&!pressed.has(j.id)){
    held.delete(j.id)
    return card(j,`<div class="said"><span>Asked earlier in this chat.</span><div class="flex wrap">
      ${button('Look again','ready-look',j.id,'quiet')}</div></div>`)
  }
  const now=held.get(j.id)
  if(now?.stamp!==stampNow()&&!reading.has(j.id))queueMicrotask(()=>read(j.id,j.ready))
  return card(j,!now?'<div class="load" role="status">Looking…</div>':
    now.error?`<p class="danger" role="alert">${h(now.error)}</p>`:readyAnswer(now.answer,j.id))
}
function forget(){
  era++
  held.clear()
  pressed.clear()
}
window.addEventListener('workspace-changing',()=>{forget();openTicked.clear()})
// Registered before the shell's own listener, so the next page is drawn without the old answer.
window.addEventListener('hashchange',forget)
// A note may have been locked in another window. What is on screen stays until the new answer is in.
window.addEventListener('focus',()=>{
  era++
  for(const id of held.keys()){const j=get(id);if(j?.ready)read(id,j.ready)}
})
document.addEventListener('toggle',event=>{
  const id=event.target.dataset?.readyTicked
  if(id===undefined)return
  if(event.target.open)openTicked.add(id)
  else openTicked.delete(id)
},true)

on('ready-look',id=>{pressed.add(id);draw()})
on('ready-open',async id=>{
  const wid=s.ws.id
  const box=dialog('Are we ready?','<div class="ready-card"><div class="load" role="status">Looking…</div></div>',{form:false,width:640})
  const answer=await action('ready.read',{id,zone:zone()},{reload:false})
  if(box.isConnected&&wid===s.ws?.id)$('.ready-card',box).innerHTML=readyAnswer(answer)
})
on('ready-go',async(value,el)=>{
  const at=value.indexOf('|'),cmd=value.slice(0,at),key=value.slice(at+1)
  if($('#dialog[open] .ready-card'))dismiss()
  await fire(cmd,key,el)
})
