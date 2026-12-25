// What briefing an agent settles: the apps and how far, the moments it stops for a yes,
// the pages it reads first and when it works.
import {api} from './api.js'
import {s,all,draw} from './state.js'
import {$,h,on,button,select,field,checkbox,area,toast} from './ui.js'
import {cadence} from './schedule-language.js'
import {heldLevel,levelName} from './levels.js'

export const levels=[['none','No access'],['read','Read only'],['ask','Changes, asks first']]
export const moneyNote='Sending, paying and deleting always ask.'
export const zoneNow=()=>s.ws.personal.zone==='Automatic'?Intl.DateTimeFormat().resolvedOptions().timeZone:s.ws.personal.zone
export const lines=text=>String(text||'').split('\n').map(line=>line.trim()).filter(Boolean)

// Connections are read only while something on screen asks, and again after a dialog closes.
let overview=null, reading=false
export function connections(){
  if(!overview&&!reading){
    reading=true
    api('connections').then(value=>{overview=value},()=>{overview={connections:[]}})
      .finally(()=>{reading=false;draw()})
  }
  return overview
}
// Coming from Settings, what is connected may have changed.
window.addEventListener('hashchange',()=>{overview=null})
document.addEventListener('close',()=>{
  if(!overview)return
  overview=null
  draw()
},true)

/** What can be done about one app for a hired agent, as things stand. */
function appState(agent,use){
  const known=connections()
  const found=(known?.connections||[]).filter(c=>c.app===use.name)
  // What the connection says wins over what was chosen at hiring.
  const level=heldLevel(found,use.name,agent)
  if(level)return `<small>${h(agent.name)} may use it: ${h(levelName(level))}</small>`
  if(use.access==='none')return '<small>No access</small>'
  if(s.catalog.apps.find(app=>app.name===use.name)?.status==='coming')return '<small>Not available yet</small>'
  if(!known)return '<small>Checking…</small>'
  const open=found.find(c=>!c.blocked)
  if(open)return button('Let '+h(agent.name)+' use it','app-allow',open.id+'|'+agent.id,'btn')
  if(found.length)return '<small>Blocked by On-device only</small>'
  return button('Connect','app-connect',use.name,'btn',`aria-label="Connect ${h(use.name)}"`)
}
// The choice made at hiring is only said while no connection holds a level.
const chosenFor=(agent,use)=>heldLevel(connections()?.connections||[],use.name,agent)?'':
  levels.find(([key])=>key===use.access)?.[1]||''
export const appRows=agent=>agent.apps.map(use=>`<div class="line"><span>${h(use.name)}
  <small>${h(chosenFor(agent,use))}</small></span>${appState(agent,use)}</div>`).join('')
on('app-allow',async key=>{
  const [id,agent]=key.split('|')
  await api(`connections/${id}/agents`,{workspace:s.ws.id,agent,allowed:true})
  overview=null
  toast('Allowed in its own private chats and schedules')
  draw()
})

export const accessRow=use=>`<div class="line" data-app="${h(use.name)}">
  ${select('access:'+use.name,use.name,levels,use.access||'read')}</div>`
function appsFields(apps){
  const rest=s.catalog.apps.filter(app=>app.status!=='coming'&&!apps.some(use=>use.name===app.name)).map(app=>app.name)
  return `<div class="stack app-access"><strong>Apps it may use</strong>
    <div class="stack" data-apps>${apps.map(accessRow).join('')}</div>
    ${rest.length?select('addApp','Add an app',[['','Choose an app'],...rest.map(name=>[name,name])],''):''}
    <small>${moneyNote} An app also has to be connected and allowed for this agent, which you can do after hiring.</small></div>`
}
function stopFields(stops){
  return `<div class="stack"><strong>Stop and ask me before</strong>
    ${stops.map((stop,i)=>checkbox('stop',h(stop.text),stop.on!==false,String(i))).join('')}
    ${area('moreStops',stops.length?'Add more, one per line':'One per line','','rows="2" maxlength="2000"')}
    <small>A model is told to wait for your yes. What Mercury itself holds back is set by the permission above.</small></div>`
}
function pageFields(chosen){
  // A room's page is read only in that room, so it is not one an agent reads before all its work.
  const pages=all('artifact').filter(a=>a.type==='Pages'&&!a.room)
  const gone=chosen.filter(id=>!pages.some(page=>page.id===id))
  if(!pages.length&&!gone.length)return ''
  return `<div class="stack"><strong>Pages to read first</strong>
    ${gone.map(id=>checkbox('reference','A removed or private page. It is skipped.',true,id)).join('')}
    ${pages.map(page=>checkbox('reference',h(page.name),chosen.includes(page.id),page.id)).join('')}
    <small>Up to 20. A model reads them before each piece of work. Local tools do not.</small></div>`
}
function timeFields(schedules){
  if(!schedules.length)return ''
  return `<div class="stack"><strong>Times it could work</strong>
    ${schedules.map((time,i)=>`<fieldset class="card stack">
      ${checkbox('time'+i,'Add, paused · '+h(cadence({frequency:time.monthDay?'Monthly':'Weekdays',
        monthDay:time.monthDay,days:time.days,at:time.at,zone:zoneNow()})),true)}
      <div class="field-row">${field('timeName'+i,'Name',time.name,'maxlength="120"')}
        ${field('timeAt'+i,'Time',time.at,'type="time"')}</div>
      ${area('timePrompt'+i,'What it does then',time.prompt,'rows="2" maxlength="12000"')}
    </fieldset>`).join('')}
    <small>Nothing runs until you start a time.</small></div>`
}
export function briefingFields(spec){
  return appsFields(spec.apps||[])+stopFields(spec.stops||[])+pageFields(spec.references||[])+
    (spec.id?'':timeFields(spec.schedules||[]))
}
/** Takes the briefing fields out of what the form collected and puts back what the server expects. */
export function readBriefing(values,form,spec){
  const list=new FormData(form)
  const apps=[...form.querySelectorAll('[data-app]')].map(row=>({name:row.dataset.app,access:list.get('access:'+row.dataset.app)}))
  const stops=[...(spec.stops||[]).map((stop,i)=>({text:stop.text,on:list.getAll('stop').includes(String(i))})),
    ...lines(values.moreStops).map(text=>({text,on:true}))]
  const schedules=(spec.id?[]:spec.schedules||[]).flatMap((time,i)=>{
    if(!values['time'+i])return []
    const prompt=values['timePrompt'+i]
    // A job's own local command goes along only while its words are the job's own.
    const local=time.local&&prompt===time.prompt?{local:time.local}:{}
    return [{name:values['timeName'+i],at:values['timeAt'+i],days:time.days,
      ...(time.monthDay?{monthDay:time.monthDay}:{}),prompt,...local}]
  })
  for(const key of Object.keys(values)){
    if(/^(access:|level:|time|addApp$|moreStops$|stop$|reference$)/.test(key))delete values[key]
  }
  Object.assign(values,{apps,stops,references:list.getAll('reference')})
  if(schedules.length)Object.assign(values,{schedules,zone:zoneNow()})
}
document.addEventListener('change',event=>{
  if(event.target.name!=='addApp'||!event.target.value)return
  const block=event.target.closest('.app-access')
  $('[data-apps]',block).insertAdjacentHTML('beforeend',accessRow({name:event.target.value,access:'read'}))
  event.target.selectedOptions[0].remove()
  event.target.value=''
})
