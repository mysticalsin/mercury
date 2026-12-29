// People, companies, projects, decisions, promises and dates, as the sources say them. Every line
// opens the source it comes from. The server only answers with what this person may still read.
import {s,all,get,lead,mainThread,path,action,afterDraw,draw} from './state.js'
import {api} from './api.js'
import {$,h,on,button,toast} from './ui.js'
import {icon} from './icons.js'
import './ready.js'
import {summary} from './brain-data.js'
import {date,dayWords} from './time.js'
import {markNext} from '../mark.ts'
import {pairs} from './staying-true.js'
import {forgetButton} from './forget.js'

const kinds={person:'Person',company:'Company',project:'Project'}
const said={mention:'Mention',decision:'Decision',promise:'Promise',task:'Task',amount:'Amount',date:'Date',
  role:'Role',link:'Link',offer:'What we sell',customers:'Who we target',market:'Who we compete with'}
// What was last read, and for which state of the workspace.
let held=null, asked=''
// The day a record's page is set to, and whose page that is. Empty is today.
let day={sub:'',on:''}
const on_=()=>day.sub===s.sub?day.on:''

const wanted=()=>s.page==='brain'&&s.id==='records'
const stamp=()=>[s.ws.id,s.ws.revision,s.sub,on_()].join('|')

async function read(){
  const now=stamp(), sub=s.sub
  asked=now
  let next
  try {
    next=sub?{page:await api(path()+'/action/records.page',{id:sub,...on_()?{on:on_()}:{}})}:{list:await api(path()+'/action/records.list',{})}
  } catch(error) {
    next={error:error.message}
  }
  if(asked!==now)return
  held={...next,wid:s.ws.id,sub,stamp:now}
  if(wanted())draw()
}
afterDraw(()=>{
  if(!s.ws)return
  // Read again on every return: saving a note does not change the workspace. Another page starts at today.
  if(day.sub&&(day.sub!==s.sub||!wanted()))day={sub:'',on:''}
  if(!wanted())asked=''
  else if(asked!==stamp())read()
})
window.addEventListener('workspace-changing',()=>{held=null;asked=''})

const opens={
  knowledge:line=>['knowledge',line.source],
  note:line=>['go','mind/notes/open:'+encodeURIComponent(line.source)],
  meeting:line=>['go','mind/meetings/open:'+encodeURIComponent(line.source)],
}
function line(item,does=''){
  const [cmd,key]=opens[item.store](item)
  const value=item.value===item.date&&/^\d{4}-\d\d-\d\d$/.test(item.value)?dayWords(item.value):item.value
  const about=[(item.types||[item.type]).map(type=>said[type]||type).join(', '),item.speaker,value&&value!==item.text?value:'',item.by==='model'?'Found by a model':'',date(item.statedOn),
    item.old?'Old, may have changed':'',item.confirmedOn>item.statedOn?'Confirmed '+date(item.confirmedOn):'',item.replacedBy?'Replaced by: '+item.replacedBy:'']
  const also=(item.also||[]).map(other=>button(h(other.title),...opens[other.store](other),'link',`aria-label="Also said in: ${h(other.title)}"`)).join('')
  return `<li><div class="said"><q>${h(item.text)}</q>${item.says?`<b>Concluded: ${h(item.says)}</b>`:''}
    <div class="flex wrap">${button(h(item.title),cmd,key,'link',`aria-label="Open the source: ${h(item.title)}" data-source="${h(item.source)}" data-passage="${h(item.text)}"`)}${also}
      <small>${h(about.filter(Boolean).join(' · '))}</small></div></div>
    ${does?`<div class="flex wrap">${does}</div>`:''}</li>`
}
const section=(title,items,empty)=>`<section class="brain-slot"><div class="line"><h3>${title}</h3><small>${items.length}</small></div>
  ${items.length?`<ul class="day-lines">${items.map(item=>line(item)).join('')}</ul>`:`<p class="upkeep-empty">${empty}</p>`}</section>`

const replaced=items=>items?.length?`<section class="brain-slot"><h3>Replaced</h3><ul class="day-lines">${items.map(item=>
  line(item,button('Put it back','claims-restore',item.id,'quiet',`aria-label="Put it back: ${h(item.text)}"`))).join('')}</ul></section>`:''

function canRead(){
  const mercury=lead(), model=mercury&&(mainThread(mercury.id)?.model||mercury.model)
  return Boolean(model&&model!=='Local tools')
}
function overview(list){
  const records=Object.entries(kinds).map(([kind,label])=>{
    const found=list.records.filter(r=>r.kind===kind)
    return found.length?`<section class="brain-slot"><div class="line"><h3>${kind==='person'?'People':kind==='company'?'Companies':'Projects'}</h3><small>${found.length}</small></div>
      <div class="flex wrap">${found.map(r=>button(`${h(r.name)} <small>${r.claims}</small>`,'go','brain/records/'+r.id,'btn',`aria-label="${h(label+' '+r.name)}"`)).join('')}</div></section>`:''
  }).join('')
  const offers=list.offers.map(o=>`<div class="line card"><span>${h(o.fromName)} and ${h(o.toName)} may be the same.</span>
    <span class="flex">${button('Join','records-join',o.from+'|'+o.to+'|1','btn')}${button('Not the same','records-join',o.from+'|'+o.to+'|','quiet')}</span></div>`).join('')
  const waiting=list.waiting.length?`<section class="brain-slot"><h3>Waiting for your yes</h3>
    <ul class="day-lines">${list.waiting.map(w=>line(w,`${button('Keep','records-review',w.id+'|1','btn',`aria-label="Keep: ${h(w.says)}"`)}${button('Not right','records-review',w.id+'|','quiet',`aria-label="Not right: ${h(w.says)}"`)}`)).join('')}</ul></section>`:''
  const concluded=list.concluded.length?section('Conclusions you kept',list.concluded,''):''
  const nothing=!list.concluded.length&&!list.records.length&&!list.decisions.length&&!list.promises.length&&!list.dates.length
  return `${pairs(list.disagreements,list.twice)}${offers}${waiting}${concluded}
    ${nothing?'<p class="upkeep-empty">Nothing yet. Save something that names a person, a date or an amount.</p>':''}
    ${records}
    ${section('Decisions',list.decisions,'No decision is written down yet.')}
    ${section('Promises',list.promises,'No promise is written down yet.')}
    ${section('Dates',list.dates,'No date is written down yet.')}
    ${replaced(list.replaced)}`
}
function record(page){
  return `${page.joined.length?`<div class="flex wrap"><small>Also:</small>${page.joined.map(j=>`<span class="flex">${h(j.key)}${button('Take apart','records-unjoin',j.key,'quiet',`aria-label="Take apart: ${h(j.key)}"`)}</span>`).join('')}</div>`:''}
    <div class="flex wrap"><label class="flex">As known on <input type="date" data-known-on value="${h(page.on||'')}"></label>
      ${page.on?button('Back to today','records-today','','quiet'):''}</div>
    ${page.on?`<p><strong>As known on ${h(date(Date.parse(page.on),{month:'long',day:'numeric',timeZone:'UTC'}))}</strong></p>
      <p class="dialog-hint">A line that was later taken out of its source is shown only to whoever wrote it.</p>`:''}
    ${page.claims.length?`<ul class="day-lines">${page.claims.map(item=>line(item)).join('')}</ul>`:
      `<p class="upkeep-empty">${page.on?'Nothing was known on this day.':'No line names this any more.'}</p>`}
    ${replaced(page.replaced)}`
}
export function records(){
  const here=held&&held.wid===s.ws.id&&held.sub===s.sub?held:null
  const reading=all('job').some(job=>job.recordsRead&&['queued','running'].includes(job.status))
  const head=s.sub?button(icon('ChevronLeft',14)+'Records','go','brain/records','quiet')+
      (here?.page?summary(here.page.name,kinds[here.page.kind])+
        `<div class="flex wrap">${button('Are we ready?','ready-open',s.sub,'btn')}${forgetButton(here.page.name)}</div>`:''):
    summary('Records','Who and what your sources speak of, each line with its source. Lines from your own notes are only yours.')+
      `<div class="flex wrap">${canRead()?button(reading?'Mercury is reading':'Read with Mercury','records-read','','btn',reading?'disabled':''):''}${forgetButton()}</div>`
  const body=!here?'<div class="load" role="status">Reading your records…</div>':
    here.error?`<p class="danger" role="alert">${h(here.error)}</p>`:
    here.page?record(here.page):overview(here.list)
  return `<div class="brain-directory records">${head}${body}</div>`
}
// The answer to what was done here is read again with the workspace.
const redo=async(op,data)=>{
  asked=''
  await action(op,data)
}
on('records-join',key=>{
  const [from,to,same]=key.split('|')
  return redo('records.join',{from,to,same:!!same})
})
on('records-unjoin',key=>redo('records.unjoin',{key}))
on('records-review',key=>{
  const [id,keep]=key.split('|')
  return redo('records.review',{id,keep:!!keep})
})
on('records-read',async()=>{
  await redo('records.read',{})
  toast('Mercury is reading. What it concludes waits here for your yes.')
})
on('claims-choose',key=>{
  const [a,b,choice]=key.split('|')
  return redo('claims.choose',{a,b,choice})
})
on('claims-join',key=>{
  const [a,b,same]=key.split('|')
  return redo('claims.join',{a,b,same:!!same})
})
on('claims-restore',id=>redo('claims.restore',{id}))
// The line that was meant is marked in the source that opens. Before the command of the button runs.
document.addEventListener('click',event=>{
  const from=event.target.closest?.('.records [data-passage]')
  if(from)markNext(from.dataset.source,from.dataset.passage)
},true)
const setDay=value=>{
  day={sub:s.sub,on:value}
  draw()
}
on('records-today',()=>setDay(''))
document.addEventListener('change',event=>{
  if(event.target.matches?.('[data-known-on]'))setDay(event.target.value)
})
