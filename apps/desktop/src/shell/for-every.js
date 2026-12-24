// "Do this for every ...": asking for it from a finished run, the list to tick, the example, and
// the threads that one request started.
import {s,action,get,all,mine,needsAction,who} from './state.js'
import {on,h,button,dialog,field,footer,rev} from './ui.js'
import {icon} from './icons.js'

// Ticks survive a redraw of the page. A newer version of the run starts from what the server holds.
const held=new Map()
const identity=j=>j.id+'|'+j.version
function choice(j){
  let found=held.get(identity(j))
  if(!found){
    const ticked=j.batchStage==='choose'?j.batch.map((_,i)=>i):j.batchPicked||[]
    held.set(identity(j),found={ticked:new Set(ticked),stop:true})
  }
  return found
}
const state=run=>!run?'':({queued:'Waiting',running:'Working',waiting:'Needs you',completed:'Done',denied:'You said no',
  failed:'Failed',cancelled:'Stopped'}[run.status]||run.status)

export function everyCard(j){
  const c=choice(j), can=needsAction(j), key=identity(j), first=j.batchStage==='choose'
  const rows=j.batch.map((item,i)=>{
    const run=item.job?get(item.job):null
    return `<label class="check"><input type="checkbox" data-every="${h(key)}" value="${i}" ${c.ticked.has(i)?'checked':''} ${!can||item.job?'disabled':''}>
      <span class="fill"><strong>${h(item.title)}</strong>${item.detail?`<small>${h(item.detail)}</small>`:''}</span>
      ${item.job?`<small>${h(state(run))}</small>`:''}</label>`
  }).join('')
  const example=j.batchStage==='ready'?get(j.batch[j.batchExample]?.job):null
  const go=first?button('Show me one first','every-example',key,'primary'):
    button(j.batchStage==='surprise'?'Go on':'Start these','every-start',key,'primary')
  return `<section class="request every" tabindex="-1" aria-label="Approval required" data-decision="${h(key)}">
    <strong>${h(j.question)}</strong>
    <p class="muted">${h(j.batchFind)} · ${c.ticked.size} of ${j.batch.length} ticked</p>
    ${example?`<small>The example, ${h(j.batch[j.batchExample].title)}</small><div class="bubble response">${h(example.result)}</div>`:''}
    <div class="stack every-list">${rows}</div>
    ${first&&can?`<label class="check"><input type="checkbox" data-every-stop="${h(key)}" ${c.stop?'checked':''}> Stop at the first surprise</label>`:''}
    <small>Anything that sends or pays still asks you, one at a time.</small>
    ${can?`<div class="flex end wrap" data-answers>${button('No','deny',key,'quiet')}${go}</div>`:`<small>Waiting for ${h(who(j.owner))}</small>`}
  </section>`
}
document.addEventListener('change',event=>{
  const el=event.target
  const key=el.dataset?.every||el.dataset?.everyStop
  if(!key)return
  const c=held.get(key)
  if(!c)return
  if(el.dataset.everyStop)c.stop=el.checked
  else{
    el.checked?c.ticked.add(Number(el.value)):c.ticked.delete(Number(el.value))
    const count=el.closest('.every')?.querySelector('.muted')
    if(count)count.textContent=count.textContent.replace(/\d+(?= of )/,c.ticked.size)
  }
})
for(const op of ['example','start'])on('every-'+op,async(key,el)=>{
  const [id,version]=key.split('|'),j=get(id)
  if(!j||j.version!==Number(version)||el.disabled)return
  const c=choice(j)
  el.disabled=true
  try{await action('every.'+op,{...rev(j),ticked:[...c.ticked].sort((a,b)=>a-b),stop:c.stop})}
  finally{el.disabled=false}
})

/** Whether a finished run can be done again for every one of something. */
export const repeatable=j=>j.status==='completed'&&mine(j)&&j.model!=='Local tools'&&j.permission!=='Read only'&&
  !j.batch&&!j.planJob&&!j.delegatedBy&&!j.schedule&&!j.toolCall&&
  !['remember','email','correct','forget','every'].includes(j.proposal?.tool)
on('every-begin',id=>{
  if(!get(id))return
  dialog('Do this for every…',field('what','For every what?','','required maxlength="200" autofocus placeholder="open invoice"')+
    '<p class="dialog-hint">Mercury first lists what it finds. Nothing is done until you tick and start.</p>'+footer('Find them'),
    {submit:v=>action('every.begin',{job:id,what:v.what.trim()})})
})

/** How far the items are, while they run. */
export function everyProgress(j){
  if(!j.batch||!['queued','running'].includes(j.status)||!j.batchPicked)return ''
  const done=j.batch.filter(item=>item.job&&['completed','failed','cancelled','denied'].includes(get(item.job)?.status)).length
  return `<small role="status">${done} of ${j.batchPicked.length} finished</small>`
}
/** One line for each thread that a request started. */
export function threadLines(j){
  return (j.threads||[]).map(t=>`<div class="outcome">${button(icon('MessageCircle',13)+h(t.title),'beside-open',t.thread,'link')}
    <span>${h(state(get(t.job)))}</span></div>`).join('')
}
