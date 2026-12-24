// A room's rules: saying one in chat, what was proposed, older versions and what can be added.
import {s,all,get,mine,action} from './state.js'
import {button,dialog,on,h,date,clock,rev,toast} from './ui.js'

const pending=room=>all('ruleProposal').filter(p=>p.room===room&&p.state==='pending')
export const ruleWaits=room=>room.kind==='room'&&mine(room)&&pending(room.id).length>0

// "From now on ..." said in a room. Only the owner adds it; anyone else proposes it.
export function ruleOffer(j){
  const room=j.room&&get(j.room)
  const text=j.prompt?.trim()||''
  if(!room||!/^from now on\b/i.test(text)||text.length>1000||room.rules?.includes(text.replace(/\s+/g,' ')))return ''
  return button(mine(room)?'Make this a rule of the room?':'Propose this as a room rule','rule-say',j.id,'btn')
}

on('rule-say',async id=>{
  const j=get(id), room=get(j.room), own=mine(room)
  await action('room.rule',{...rev(room),text:j.prompt.trim()})
  toast(own?'Added to the room rules.':'Sent to the room owner.')
})

// What a newer release of the hired team would add.
function newer(room){
  const team=room.template&&s.catalog?.teams.find(t=>t.name===room.template)
  return team?team.schedules.filter(k=>k.since>(room.teamVersion||1)):[]
}
const scheduled=(room,prompt)=>all('schedule').some(k=>k.room===room&&k.prompt===prompt)

export function roomExtras(room){
  const added=mine(room)?newer(room):[]
  const offer=(kind,prompt,label)=>mine(room)&&!scheduled(room.id,prompt)?button(label,'room-standing',room.id+'|'+kind,'btn'):''
  const here=(room.guests||[]).map(g=>`<p>${h(g.name)} is here from outside Mercury (${h(g.host)}). A message that starts with @${h(g.name)} is sent there after your yes.</p>`).join('')
  return `${here}${button(ruleWaits(room)?'Rules · '+pending(room.id).length+' proposed':'Rules and history','rules',room.id,'btn')}
    ${offer('review','/review-week','Add a weekly review, off')}
    ${offer('money','/way money','Add a weekly money check, off')}
    ${added.length?`<div class="card stack"><strong>A newer ${h(room.template)} is available</strong>
      <p>It adds ${added.map(k=>h(k.name)).join(', ')}. New schedules arrive paused.</p>
      ${button('Add what is new','team-newer',room.id,'btn')}</div>`:''}`
}

const zone=()=>Intl.DateTimeFormat().resolvedOptions().timeZone
on('room-standing',async key=>{
  const [id,kind]=key.split('|')
  await action('room.review',{id,zone:zone(),kind})
  toast('Added, switched off. Switch it on under Schedules.')
})
on('team-newer',async id=>{
  await action('room.team-update',{...rev(get(id)),zone:zone()})
  toast('Added, switched off.')
})

async function show(id){
  const room=get(id), owner=mine(room)
  const {versions}=await action('room.rule-history',{id})
  const waiting=pending(id)
  dialog('Room rules',`<h3>${h(room.name)}</h3><p class="prewrap">${h(room.rules||'No rules yet.')}</p>
    ${waiting.length?`<h4>Proposed</h4>${waiting.map(p=>`<div class="card stack"><p class="prewrap">${h(p.text)}</p>
      <small>${h(p.owner)}</small>${owner?`<div class="line">${button('Decline','rule-decline',p.id,'quiet')}${button('Add to the rules','rule-accept',p.id,'primary')}</div>`:'<small>Waiting for the owner.</small>'}</div>`).join('')}`:''}
    <h4>History</h4>${versions.length?versions.map((v,i)=>`<details class="revision"><summary>${date(v.at)} ${clock(v.at)} · ${h(v.by)}</summary>
      <p class="prewrap">${h(v.rules||'No rules.')}</p>
      ${owner&&i?button('Restore','rules-restore',id+'|'+v.version,'btn'):''}</details>`).join(''):'<small>Nothing has changed yet.</small>'}`,
    {form:false,width:490})
}
on('rules',show)
for(const accept of [true,false])on(accept?'rule-accept':'rule-decline',async id=>{
  const p=get(id)
  await action('room.rule-decide',{...rev(p),accept})
  await show(p.room)
})
on('rules-restore',async key=>{
  const [id,from]=key.split('|')
  await action('room.rules-restore',{...rev(get(id)),from:Number(from)})
  await show(id)
})
