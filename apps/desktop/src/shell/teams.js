import {ValidationError} from './validation.js'
import {s,all,agents,get,mine,action,navigate,lead,mainThread,draw} from './state.js'
import {icon,face} from './icons.js'
import {$,h,on,button,field,select,area,checkbox,dialog,dismiss,footer,toast,rev} from './ui.js'
import {appMeta} from './apps.js'
import {scheduleEditor} from './schedules.js'
import {firstJobCard,offerFirstJob} from './first-job.js'
import {appRows,levels,moneyNote,zoneNow} from './briefing.js'
import {cadence} from './schedule-language.js'

const tools=['Brain','Attachments','Artifacts','Drafts','Memory','Delegation']
export const existing=template=>agents().find(a=>a.template===template)
export const appIcons=names=>names.map(name=>{
  const app=s.catalog.apps.find(a=>a.name===name)
  const {glyph,tint}=app?appMeta(app):{glyph:'Plug',tint:'#aaa'}
  return `<span aria-label="${h(name)}" data-tip="${h(name)}" role="img" style="color:${tint}">${icon(glyph,16,2.5)}</span>`
}).join('')
export const teamFaces=(team,size=40)=>`<span class="team-faces">${team.agents.map(a=>face(a,size)).join('')}</span>`
const getTeam=name=>s.catalog.teams.find(t=>t.name===name)
const weekdays=['Mondays','Tuesdays','Wednesdays','Thursdays','Fridays','Saturdays','Sundays']
const when=plan=>plan.monthDay?'Monthly on day '+plan.monthDay:plan.days.length===1?weekdays[plan.days[0]]:'Weekdays'
const planText=team=>team.schedules.map(plan=>h(plan.name)+' · '+plan.at+' · '+when(plan)).join('<br>')
function appsList(apps){
  return apps.map(name=>button(appIcons([name])+h(name),'app-detail',name,'btn')).join('')
}
// What a new agent will think with: the workspace's model, or else this member's own.
function newModel(){
  const shared=s.ws.workspace.model, own=s.ws.member.ownModel
  return shared==='Local tools'&&(s.session.capabilities.models||[]).includes(own)?own:shared
}
export function proposalCard(job){
  const team=getTeam(job.teamProposal)
  if(!team) return ''
  const hired=all('hire').find(k=>k.job===job.id)
  const room=get(hired?.target)
  return `<div class="team-proposal request">
    <div class="line"><h3>${h(team.name)}</h3><span class="flex">${appIcons(team.apps)}</span></div>
    ${teamFaces(team,30)}
    ${team.agents.map(role=>`<div class="line"><span>${h(role.name)}</span><small>${existing(role.name)?'Yours':'New'}</small></div>`).join('')}
    ${team.schedules.length?`<small>${planText(team)}</small>`:''}
    <p class="dialog-hint">${hired?'Hired':h(newModel())+' · Ask me first · No app access yet'}</p>
    <div class="flex end">
    ${button('See the team','team-detail',team.name,'btn')}
    ${hired?room?button('Open '+h(room.name),'agent',room.id,'primary'):'<small>Room unavailable</small>':button('Hire team','team-start',job.id,'primary')}
    </div></div>`
}
on('team-propose',async name=>{
  const a=lead()
  const thread=mainThread(a.id)
  await action('job.send',{thread:thread.id,prompt:'/team '+name},{nonce:crypto.randomUUID()})
  navigate('agents/'+a.id)
})
on('team-detail',name=>{
  const team=getTeam(name)
  const count=team.agents.filter(a=>existing(a.name)).length
  dialog(team.name,`<div class="line">${teamFaces(team)}<small>${team.agents.length} agents</small></div>
    <h3>What it manages</h3><p class="dialog-hint">${h(team.purpose)}</p>
    <div class="line"><h3>Who’s on it</h3><small>${count} in ${h(s.ws.name)}</small></div>
    ${team.agents.map(a=>`<div class="flex">
      ${face(a,34)}<span class="fill"><b>${h(a.name)}</b><small class="block-copy">${h(a.purpose)}</small></span>
      ${existing(a.name)?`<span class="pill">In ${h(s.ws.name)}</span>`:''}</div>`).join('')}
    <h3>Apps</h3><div class="flex wrap">${appsList(team.apps)}</div>
    <h3>Schedules</h3>
    <p class="dialog-hint">${planText(team)||'No preset schedules configured.'}</p>
    ${button('Build with Mercury '+icon('ArrowRight'),'team-propose',name,'primary')}`,
    {width:576,form:false,cls:'side-sheet team-detail'})
})
/** The lead's first words in a hired team's room. Written by the app from the roles, not by a model. */
export function roomIntro(room){
  const intro=room.intro
  if(!intro)return ''
  const name=get(intro.lead)?.name||'the lead'
  return `<div class="bubble team-intro"><p>I’m ${h(name)}, the lead of this team. Here is who does what.</p>
    <ul>${intro.members.map(m=>`<li><b>${h(get(m.id)?.name||m.name)}</b> ${h(m.does)}</li>`).join('')}</ul>
    <small>Written by Mercury, not by a model.</small></div>`
}
function roleStep(team,state){
  return `${field('team','Room name',state.name,'required maxlength="100" autofocus')}
    ${team.agents.map((a,i)=>{
      const list=[['new','Hire new'],['skip','Leave out'],...agents().filter(v=>!v.lead).map(v=>[v.id,'Use '+v.name])]
      return `<fieldset class="team-role card stack">
        <legend>${face(a,22)} ${h(a.name)} ${i?'':' · Lead'}</legend>
        <small>${h(a.purpose)}</small>
        <div class="field-row">${i?select('choice'+i,'Fill role',list,state.choices[i]):'<p class="muted">New lead</p>'}
          ${field('name'+i,'Agent name',state.names[i],'required maxlength="64"')}</div>
      </fieldset>`
    }).join('')}`
}
function permissionStep(team,state){
  return `<p class="dialog-hint">Choose the local tools for each new agent. Existing agents keep their permissions. New agents cannot use an app until you allow it. ${moneyNote}</p>
    ${team.agents.map((a,i)=>state.choices[i]!=='new'?'':`<fieldset class="team-role card stack">
      <legend>${face(a,22)} ${h(state.names[i])}</legend>
      ${a.apps.map(app=>select('access:'+i+':'+app,app,levels,state.access[i][app])).join('')}
      <div class="field-row">${tools.map(t=>checkbox('tool'+i,h(t),state.tools[i].includes(t),t)).join('')}</div>
    </fieldset>`).join('')}`
}
function locationStep(team,state){
  const plans=team.schedules.filter(k=>state.choices[team.agents.findIndex(a=>a.name===k.role)]!=='skip')
  return `<div class="line">${icon('Laptop')}<b class="fill">This computer</b>${icon('Check')}</div>
    ${s.ws.admin?select('scope','Agent visibility',[['private','Just me'],['workspace','Workspace']],state.shared?'workspace':'private'):''}
    <small>Shared agents can join a room with other people. Only the people you add to the room see its conversation.</small>
    ${plans.length?`<h3>Schedules</h3>
      <p class="dialog-hint">An agent with a model is asked in plain words; one without runs a built-in local tool instead. Each is saved paused. Review and enable it in the agent’s Schedules panel.</p>
      ${plans.map(a=>checkbox('plan',h(a.name+' · '+a.role+' · '+a.at+' '+when(a)),state.plans.includes(a.name),a.name)).join('')}
      ${field('zone','Time zone',state.zone,'required')}`:''}`
}
function finalStep(team,state){
  return `<h3>${h(state.name)}</h3><p>${h(team.purpose)}</p>
    ${team.agents.map((role,i)=>{
      const id=state.choices[i]
      if(id==='skip') return ''
      const a=get(id)
      return `<div class="flex">
        ${face(a||role,26)}<span class="fill">${h(a?.name||state.names[i])}
          <small class="block-copy">${h(role.name)} · ${a?'Existing':state.shared?'New workspace agent':'New private agent'}</small></span>
        <small>${h(a?.permission||'Ask me first')}</small></div>`
    }).join('')}
    <p class="dialog-hint">This computer · ${state.shared?'Shared agents, room participants by invitation':'Private room'} · No app connections</p>
    ${state.plans.length?`<h3>Paused schedules</h3><p>${h(state.plans.join(', '))}</p>`:''}`
}
function hireWizard(team,proposal=''){
  const state={
    name:team.name.replace(/ team$/,''),
    names:team.agents.map(a=>a.name),choices:team.agents.map((a,i)=>i&&existing(a.name)?.id||'new'),
    tools:team.agents.map(()=>[...tools]),shared:false,
    access:team.agents.map(a=>Object.fromEntries((a.apps||[]).map(app=>[app,(a.write||[]).includes(app)?'ask':'read']))),plans:team.schedules.map(k=>k.name),
    zone:s.ws.personal.zone==='Automatic'?Intl.DateTimeFormat().resolvedOptions().timeZone:s.ws.personal.zone
  }
  const steps=[roleStep,permissionStep,locationStep,finalStep]
  const titles=['Who fills each role','What your team may do','Where it works','One last look']
  function step(i){
    const form=dialog(titles[i],`<small>${h(team.name)} · ${i+1} of 4</small>${steps[i](team,state)}
      <footer class="form-end"><button type="button" class="quiet" data-back>${i?'Back':'Cancel'}</button>
        <button type="submit" class="primary">${i===3?'Hire the team':'Continue'}</button></footer>`,{
      cls:'side-sheet hire-team',width:576,submit:async (values,box)=>{
        const list=new FormData(box)
        if(i===0){
          state.name=values.team
          state.names=team.agents.map((a,n)=>values['name'+n]||state.names[n])
          state.choices=team.agents.map((a,n)=>values['choice'+n]||'new')
          const reusable=state.choices.filter(v=>get(v))
          if(reusable.length!==new Set(reusable).size) throw new ValidationError('Choose a different agent for each role.')
        }else if(i===1){
          state.tools=team.agents.map((a,n)=>state.choices[n]==='new'?list.getAll('tool'+n):state.tools[n])
          if(team.agents.some((a,n)=>state.choices[n]==='new'&&a.apps.length)){
            state.access=team.agents.map((a,n)=>Object.fromEntries((a.apps||[]).map(app=>[app,values['access:'+n+':'+app]||state.access[n][app]])))
          }
        }else if(i===2){
          state.shared=values.scope==='workspace'
          if(state.shared&&state.choices.some(id=>get(id)?.scope==='private')) throw new ValidationError('Use shared agents only, or keep the team private.')
          state.plans=list.getAll('plan')
          state.zone=values.zone||state.zone
        }else{
          const byName=arr=>Object.fromEntries(team.agents.map((a,n)=>[a.name,arr[n]]))
          const result=await action('team.hire',{
            name:state.name,template:team.custom?'':team.name,proposal,shared:state.shared,
            names:byName(state.names),choices:byName(state.choices),tools:byName(state.tools),
            zone:state.zone,schedules:state.plans,
            access:Object.fromEntries(team.agents.flatMap((a,n)=>
              state.choices[n]==='new'&&a.apps.length?[[a.name,state.access[n]]]:[])),
            ...(team.custom?{custom:team.agents.map(({name,purpose,face})=>({name,purpose,face})),goal:team.purpose}:{})
          })
          navigate('agents/'+result.room.id)
          return
        }
        step(i+1)
      }})
    $('[data-back]',form).onclick=()=>i?step(i-1):dismiss()
    if(i===0){
      const sync=()=>team.agents.forEach((a,n)=>{
        if(!n) return
        const input=form.elements['name'+n]
        input.disabled=form.elements['choice'+n].value!=='new'
        input.parentElement.hidden=input.disabled
      })
      form.onchange=sync
      sync()
    }
  }
  step(0)
}
on('team-start',key=>{
  const job=get(key)
  hireWizard(getTeam(job.teamProposal),job.id)
})
on('team-custom',()=>{
  dialog('Build a team',`${field('name','Team name','','maxlength="90" required autofocus')}
    ${area('purpose','What does the team do?','','maxlength="1800" rows="3" required')}
    ${area('roles','Roles, one per line','','placeholder="Lead: coordinate the work&#10;Writer: edit the brief" rows="7" required')}
    <small>The first role becomes lead. Put a colon or a hyphen after each name to add its job. You can review and change roles before hiring.</small>
    ${footer('Review roles')}`,{width:520,submit:({name,purpose,roles})=>{
      const members=roles.split('\n').map(r=>r.trim()).filter(Boolean).map((line,i)=>{
        // A colon, a dash, a tab, or a hyphen with spaces around it. A hyphen inside a word stays.
        const at=/\s*[:\u2013\u2014\t]\s*|\s+-\s+/.exec(line)
        const title=at?line.slice(0,at.index):line, job=at?line.slice(at.index+at[0].length):''
        return {name:title.trim(),purpose:job.trim()||purpose,face:s.catalog.faces[i+1],apps:[]}
      })
      if(!members.length||members.length>12||members.some(r=>!r.name||r.name.length>64)) throw new ValidationError('Enter 1 to 12 roles with names up to 64 characters.')
      if(new Set(members.map(m=>m.name.toLowerCase())).size!==members.length) throw new ValidationError('Choose distinct role names.')
      hireWizard({name,purpose,agents:members,schedules:[],custom:true})
    }})
})

on('catalog-hire',async(name,el)=>{
  el.disabled=true
  try{
    const timed=s.catalog.agents.find(a=>a.name===name)?.time
    const agent=await action('catalog.hire',{template:name,...(timed&&{zone:zoneNow()})})
    toast(agent.name+' · This computer')
    navigate('agents/'+agent.id)
  }finally{el.disabled=false}
})
// A job hired before apps were recorded on the agent still names them in the catalogue.
const jobApps=a=>a.apps?.length?a.apps:
  (s.catalog.agents.find(t=>t.name===a.template)?.apps||[]).map(name=>({name}))
const offered=a=>all('schedule').filter(k=>k.agent===a.id&&k.suggested&&!k.enabled)
function stopSwitches(a){
  const kept=s.filters.stops?.[a.id]
  return kept?.version===a.version?kept.on:(a.stops||[]).map(stop=>stop.on!==false)
}
export function setupCard(a){
  if(a.kind!=='agent'||!mine(a)||a.archived)return ''
  if(!a.setup)return firstJobCard(a)
  const next=(label,cls='btn')=>button(label,'setup-next',a.id,cls)
  const inner={
    apps:()=>`<h3>Apps this job needs</h3>
      <p class="dialog-hint">Nothing is used until an app is connected and you allow this agent. ${moneyNote}</p>
      <div class="stack">${appRows({...a,apps:jobApps(a)})}</div>
      <div class="flex end">${next('Later')}</div>`,
    schedule:()=>{
      const times=offered(a)
      return `<h3>When should I work?</h3>
      ${times.map(time=>`<div><b>${h(time.name)}</b><small class="block-copy">${h(cadence({...time,zone:zoneNow()}))}</small>
        <small class="block-copy">${h(time.prompt)}</small></div>`).join('')}
      <p class="dialog-hint">${times.length?'Paused until you say yes.':'Set up a local schedule or start with a message.'}</p>
      <div class="flex end">${next('Not now','quiet')}${times.length?button('Set it','setup-start',a.id,'primary'):
        button('New schedule','setup-schedule',a.id,'btn')}</div>`
    },
    checks:()=>{
      const on=stopSwitches(a)
      return `<h3>When do I stop and ask you?</h3>
      <p class="dialog-hint">A model is told to wait for your yes at the moments switched on. What Mercury itself holds back is set by the permission, ${h(a.permission)}.</p>
      ${(a.stops||[]).map((stop,i)=>`<div class="line"><span>${h(stop.text)}</span>${button('<i></i>','setup-stop',a.id+'|'+i,'switch',
        `role="switch" aria-checked="${on[i]}" aria-label="${h(stop.text)}" data-focus="stop-${a.id}-${i}"`)}</div>`).join('')}
      <div class="flex end">${next('Finish setup','primary')}</div>`
    }
  }
  return `<div class="setup-card request" data-setup="${a.id}">${inner[a.setup]()}</div>`
}
on('setup-schedule',key=>{
  const a=get(key)
  scheduleEditor({thread:mainThread(key).id,name:a.name+' briefing',prompt:'/today',
    finish:()=>action('agent.setup',{...rev(a),stage:'schedule'})})
})
on('setup-stop',key=>{
  const [id,index]=key.split('|')
  const a=get(id)
  const chosen=[...stopSwitches(a)]
  chosen[index]=!chosen[index]
  s.filters.stops||={}
  s.filters.stops[id]={version:a.version,on:chosen}
  draw()
})
async function finishStep(id,el,values){
  const a=get(id), wid=s.ws.id
  el.disabled=true
  try{
    await action('agent.setup',{...rev(a),stage:a.setup,...values})
    if(s.ws?.id!==wid)return
    if(a.setup==='checks'){
      if(s.filters.stops)delete s.filters.stops[id]
      if(s.page==='agents'&&s.id===id)offerFirstJob(id)
    }
  }finally{el.disabled=false}
}
on('setup-next',(id,el)=>{
  const a=get(id)
  return finishStep(id,el,a.setup==='checks'&&a.stops?.length?{stops:stopSwitches(a)}:{})
})
on('setup-start',(id,el)=>finishStep(id,el,{start:true,zone:zoneNow()}))
