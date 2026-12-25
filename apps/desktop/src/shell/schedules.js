import {signalDraft} from './companion.js'
import {s,action,get,lead,mine,all,agents,draft,draw,afterDraw} from './state.js'
import {focusComposer,targetAgent} from './conversation.js'
import {showThread} from './panes.js'
import {$,$$,on,h,button,dialog,field,area,footer,rev,toast,checkbox,select,choices,fields} from './ui.js'
import {changeRequest,parseSchedule,propose,days,awayWords,cadence} from './schedule-language.js'
import {here} from '../place.ts'
export {scheduleState,when} from './schedule-details.js'

const options=['Once','Hourly','Daily','Weekdays','Monthly']
function defaults(){
  const zone=s.ws.personal.zone
  return {frequency:'Daily',at:'07:00',zone:zone==='Automatic'?Intl.DateTimeFormat().resolvedOptions().timeZone:zone,
    interval:1,endHour:20,monthDay:1,days:[0,1,2,3,4],enabled:true,notify:true,away:'Skip',skipWeekends:false,ask:false,
    look:false,sources:[],fullDaily:false,perDay:0}
}
function frequencyFields(item){
  return `<div class="field-row">${field('at','Time',item.at,'type="time" required')}${field('zone','Time zone',item.zone,'required list="zone-names"')}</div>
    <datalist id="zone-names">${(Intl.supportedValuesOf?.('timeZone')||[]).map(z=>`<option value="${h(z)}"></option>`).join('')}</datalist>
    <section data-for="Once">${field('onDate','Date',item.onDate,'type="date"')}</section>
    <section class="field-row" data-for="Hourly">${select('interval','Every (hours)',[1,2,3,4,6,12],item.interval)}${field('endHour','Last hour',item.endHour,'type="number" min="0" max="23"')}</section>
    <section class="flex wrap" data-for="Weekdays">${days.map((label,i)=>checkbox('days',label,item.days.includes(i),i)).join('')}</section>
    <section data-for="Monthly">${field('monthDay','Day of the month',item.monthDay,'type="number" min="1" max="31"')}</section>`
}
// The agent's model, or one of its own. One that is gone stays listed, so saving says so.
function modelChoices(current){
  const known=s.session.capabilities.models
  return [['','The agent’s model'],...(current&&!known.includes(current)?[current,...known]:known).map(name=>[name,name])]
}
// What is looked at before a run, to skip it when nothing is new.
function lookFields(item){
  const chosen=kind=>(item.sources||[]).filter(source=>source.kind===kind)
  const has=(kind,id)=>chosen(kind).some(source=>source.id===id)
  const files=all('artifact')
  return `<div class="schedule-look stack">${checkbox('look','Look first, and run only when something is new',item.look)}
    <fieldset class="stack" data-look><legend class="sr">What to look at</legend>
      ${field('lookPage','Web pages, separated by spaces',chosen('page').map(source=>source.address).join(' '),'placeholder="https://"')}
      ${all('folder').map(f=>checkbox('lookFolder','Folder '+h(f.name),has('folder',f.id),f.id)).join('')}
      ${chosen('file').map(source=>checkbox('lookFile',h(get(source.id)?.name||'Unavailable file'),true,source.id)).join('')}
      ${files.length?select('lookFile','A file or page',[['','None'],...files.filter(f=>!has('file',f.id)).map(f=>[f.id,f.name])],''):''}
      ${checkbox('lookKnowledge','Saved knowledge',!!chosen('knowledge').length)}
      ${checkbox('lookNotes','Your notes',!!chosen('notes').length)}
      ${checkbox('fullDaily','Run at least once a day even without news',item.fullDaily)}
      <small>The look asks no model and changes nothing.</small>
    </fieldset></div>`
}
const looks=plan=>!plan.look?'Off':(plan.sources||[]).map(source=>source.address||get(source.id)?.name||source.kind).join(', ')+
  (plan.fullDaily?' · one full run a day':'')
const cost=model=>model==='Local tools'?'Cost: no model charge. Local tools ask no model.':
  'Cost not known. Mercury has no price list for this model.'
function differences(before,after){
  const rows=[
    ['Name',before.name,after.name],['Instructions',before.prompt,after.prompt],['Model',before.model||'The agent’s model',after.model||'The agent’s model'],['When',cadence(before),cadence(after)],
    ['While away',awayWords(before.away),awayWords(after.away)],['Status',before.enabled,after.enabled],
    ['Look first',looks(before),looks(after)],['Runs a day',String(before.perDay||0),String(after.perDay)],
    ['Ask me first',!!before.ask,after.ask],['Job for the lead',!!before.leadJob,after.leadJob],
    ['Notify me',before.notify!==false,after.notify]
  ]
  const value=v=>h(typeof v==='boolean'?(v?'On':'Off'):v)
  const changes=rows.filter(([,a,b])=>a!==b)
  return !changes.length?'':`<small>Before and after</small>${changes.map(([name,a,b])=>`<p class="prewrap"><strong>${name}</strong> · <del>${value(a)}</del> → ${value(b)}</p>`).join('')}`
}
function planValues(box,rooms){
  const data=fields(box)
  const room=rooms.find(r=>r.id===box.elements.room.value)
  const agent=box.elements.agent.value
  const form=new FormData(box), picked=name=>form.getAll(name).filter(Boolean)
  const sources=[
    ...String(data.lookPage||'').split(/\s+/).filter(Boolean).map(address=>({kind:'page',address})),
    ...picked('lookFolder').map(id=>({kind:'folder',id})),...picked('lookFile').map(id=>({kind:'file',id})),
    ...data.lookKnowledge?[{kind:'knowledge'}]:[],...data.lookNotes?[{kind:'notes'}]:[]]
  for(const key of ['describe','lookPage','lookFolder','lookFile','lookKnowledge','lookNotes'])delete data[key]
  return {...data,look:!!data.look,fullDaily:!!data.fullDaily,perDay:+data.perDay||0,sources,agent,room:room?.id||'',roomVersion:room?.version,enabled:!!data.enabled,notify:!room&&!!data.notify,
    leadJob:!!room&&!!data.leadJob,ask:!!data.ask,skipWeekends:!!data.skipWeekends,
    interval:+data.interval,endHour:+data.endHour,monthDay:+data.monthDay,days:new FormData(box).getAll('days').map(Number)}
}
/** What a sentence proposes, among the agents, models and folders this person has. */
function proposal(sentence,agent){
  return propose(sentence,{agent,agents:agents(),models:s.session.capabilities.models,folders:all('folder'),zone:defaults().zone})
}
export function scheduleEditor({existing,thread,prompt,name,finish,parsed,why,timing}={}) {
  const t=thread&&get(thread), target=t&&get(t.target)
  const agent=existing?get(existing.agent):target?targetAgent(target):lead()
  if(!agent||agent.archived)return toast('Restore this agent before setting a schedule.',true)
  const sourceDraft=thread?draft(thread).text:''
  const item={...defaults(),prompt:prompt||'',name:name||'',agent:agent.id,room:t?.room||'',...existing&&{away:'Wait'},...existing,...parsed}
  // A one-time schedule has no next time to wait for: missed, it runs when Mercury is back.
  const missed=frequency=>frequency==='Once'?'Wait':'Skip'
  if(!existing&&!parsed?.away)item.away=missed(item.frequency)
  const roomOptions=all('room').filter(room=>existing?room.id===item.room:
    item.room?room.id===item.room:!thread||agent.lead||room.agents.includes(agent.id))
  const roomFixed=!!existing||!!item.room||!roomOptions.length
  const initialRoom=roomOptions.find(room=>room.id===item.room)
  const labels=roomOptions.map(room=>[room.id,room.name])
  const available=agents()
  const originalAudience=existing?.scope==='workspace'?'Shared with this workspace':'Only you'
  const picked=get(item.agent)||agent
  const form=dialog(existing?'Edit schedule':'New schedule',`
    ${existing?'':`<div class="flex schedule-describe">${field('describe','Describe it in one sentence','','class="fill" placeholder="Every weekday at 9 check for new replies"')}
      ${button('Fill in','schedule-propose','','btn')}</div>`}
    ${timing?`<small>The automation ran on “${h(timing)}”. That timing is not carried over. Choose below when the agent runs.</small>`:''}
    ${why?`<div class="card stack schedule-why"><strong>Proposed from your sentence</strong>
      ${why.map(([name,value,reason])=>`<div><small>${h(name)} · ${h(value)}</small><small class="quieter">${h(reason)}</small></div>`).join('')}
      <small>Change anything below before you save.</small></div>`:''}
    ${field('name','Name',item.name,'required maxlength="120" placeholder="Daily briefing" autofocus')}
    ${area('prompt','What should happen?',item.prompt,'required maxlength="12000" rows="3" placeholder="/today"')}
    ${roomFixed?`<input type="hidden" name="room" value="${h(item.room)}">`:select('room','Where should the answer appear?',[['','Only you'],...labels],item.room)}
    <div class="field-row">${select('agent','Agent',[],picked.id,'required')}
      ${select('frequency','Repeat',options,item.frequency)}</div>
    ${select('model','Model',modelChoices(item.model),item.model||'')}
    ${frequencyFields(item)}
    ${lookFields(item)}
    ${field('perDay','Runs a day at most, 0 for no limit',item.perDay||0,'type="number" min="0" max="24"')}
    ${select('away','While the server is away',['Skip','Wait'].map(away=>[away,awayWords(away)]),item.away)}
    <div class="flex wrap">${checkbox('enabled','Enabled',item.enabled)}${checkbox('skipWeekends','Skip weekends',item.skipWeekends)}
      ${checkbox('notify','Notify me',item.notify!==false)}${checkbox('leadJob','Start a job for the room lead',item.leadJob)}</div>
    ${checkbox('ask','Always ask before saving, even with Just do it',item.ask)}
    <small class="schedule-cost"></small>
    <small class="schedule-scope"></small>
    ${existing?'<div class="schedule-delta" aria-live="polite"></div>':''}
    ${footer(existing?'Save':'Create schedule')}`,{
    width:510,cls:'schedule-editor',
    submit:async (_,box)=>{
      const values=planValues(box,roomOptions)
      const wid=s.ws.id
      await action('schedule.save',{...values,...(existing?rev(existing):{})})
      if(wid!==s.ws?.id)return
      if(thread&&!finish&&draft(thread).text===sourceDraft){s.drafts.delete(thread);signalDraft(thread);draw()}
      if(finish)await finish(values.enabled)
      toast(existing?'Schedule updated':'Schedule created')
    }
  })
  const e=form.elements
  form.fill=()=>{
    const sentence=e.describe.value.trim()
    if(!sentence)return e.describe.focus()
    const next=proposal(sentence,get(e.agent.value)||agent)
    scheduleEditor({thread,finish,timing,parsed:next.values,why:next.why})
  }
  function updateAudience(room){
    const list=room?available.filter(a=>room.agents.includes(a.id)):available
    e.agent.innerHTML=choices(list.map(a=>[a.id,a.name]),room&&!existing?room.lead:picked.id)
    e.notify.closest('label').hidden=!!room
    e.leadJob.closest('label').hidden=!room
    e.leadJob.disabled=!room||!!existing&&agent.id!==room.lead
    if(e.leadJob.disabled)e.leadJob.checked=false
    $('.schedule-scope',form).textContent=(room?'Everyone in '+room.name+' can see this schedule, instructions and answers.':originalAudience+'.')+
      ' Runs on '+here()+' under the agent’s permissions.'
    $('[type="submit"]',form).textContent=existing?'Save':room?.members.length?'Share and create':'Create schedule'
  }
  function update(event){
    const room=roomOptions.find(r=>r.id===e.room.value)
    if(event?.target===e.room)updateAudience(room)
    if(!existing&&event?.target===e.frequency)e.away.value=missed(e.frequency.value)
    if(room&&e.leadJob.checked)e.agent.value=room.lead
    e.agent.disabled=!!existing||(!room&&!!thread&&!why)||!!(room&&e.leadJob.checked)
    $('[data-look]',form).hidden=!e.look.checked
    $('.schedule-look',form).hidden=e.frequency.value==='Once'
    $('.schedule-cost',form).textContent=cost(e.model.value||get(e.agent.value)?.model)
    $$('[data-for]',form).forEach(el=>el.hidden=e.frequency.value!==el.dataset.for)
    e.onDate.required=e.frequency.value==='Once'
    if(existing){
      const body=changes()
      const delta=$('.schedule-delta',form)
      delta.hidden=!body
      delta.innerHTML=body
    }
  }
  function changes(){return differences(itemForComparison(existing),planValues(form,roomOptions))}
  updateAudience(initialRoom)
  form.oninput=update
  form.onchange=event=>{if(event.target!==e.room)update(event)}
  update()
}
function itemForComparison(existing){
  return {...existing,notify:existing.room?false:existing.notify!==false}
}

function ask(thread){
  const t=get(thread), text=draft(thread).text
  const change=changeRequest(text)
  if(change){
    const matches=all('schedule').filter(i=>i.thread===t.id&&i.name===change.name&&mine(i))
    if(matches.length!==1)return toast('Open the exact schedule and choose Edit. Its name is missing or ambiguous here.',true)
    const existing=matches[0]
    const parsed=parseSchedule(change.change)
    const mode=change.change.toLowerCase()
    const settings=parsed?{...parsed.settings,prompt:parsed.prompt||existing.prompt}:
      ['pause','resume'].includes(mode)?{enabled:mode==='resume'}:null
    if(!settings&&change.change)return toast('Specify a cadence, Pause or Resume. You can also use Edit.',true)
    return scheduleEditor({thread,existing,parsed:settings})
  }
  const sentence=text.replace(/^Set up a schedule to /i,'').trim()
  if(!sentence)return scheduleEditor({thread})
  const next=proposal(text,targetAgent(get(t.target))||lead())
  return scheduleEditor({thread,parsed:next.values,why:next.why})
}
on('schedule-propose',()=>$('#dialog form').fill())
document.addEventListener('keydown',event=>{
  if(event.key!=='Enter'||event.isComposing||!event.target.matches('#dialog [name=describe]'))return
  event.preventDefault()
  $('#dialog form').fill()
})
let changing=''
on('schedule-change',id=>{
  const item=get(id)
  if(!item||!mine(item))return
  if(draft(item.thread).text.trim())return scheduleEditor({existing:item})
  changing=item.id
  showThread(get(item.thread))
})
afterDraw(()=>{
  if(!changing)return
  const item=get(changing)
  if(!item){changing='';return}
  const chat=$('.conversation .composer[data-thread="'+item.thread+'"]')
  if(!chat)return
  changing=''
  queueMicrotask(()=>{
    if(chat.isConnected&&!draft(item.thread).text.trim())focusComposer(item.thread,'main','Change the schedule “'+item.name+'” to ')
  })
})
on('schedule-prefill',id=>{
  const value=draft(id)
  if(value.delegate||value.attachments.length||value.skill||value.handoff)return toast('Keep this draft or clear the attachments and selections before starting a schedule.',true)
  if(value.text.trim())return ask(id)
  focusComposer(id,'main','Set up a schedule to ')
})
on('schedule-prompt',ask)
on('daily-brief',()=>scheduleEditor({name:'Brief me every morning at 7 AM',prompt:'/today'}))
on('schedule-new',()=>scheduleEditor())
on('schedule-edit',id=>scheduleEditor({existing:get(id)}))
