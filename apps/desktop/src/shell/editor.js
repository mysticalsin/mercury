import {api,download} from './api.js'
import {briefingFields,readBriefing,levels} from './briefing.js'
import {clean} from './import-reader.js'
import {s,all,action,get,mine,agents,navigate,mainThread,path} from './state.js'
import {findSchedule} from './schedule-language.js'
import {cadence} from './schedule-details.js'
import {scheduleEditor} from './schedules.js'
import {face} from './icons.js'
import {$,area,button,checkbox,checked,confirmAction,dialog,disabled,field,footer,h,on,rev,row,select,toast} from './ui.js'

const presets=['Chase late invoices','Find leads in Toronto','Draft this week’s posts','Sort my inbox','Screen applicants','Answer support tickets']
const presetTemplates=['Collections','Research partner','Social','Inbox triage','Recruiter','Customer success']
const tools=['Brain','Attachments','Artifacts','Drafts','Memory','Delegation']
export const permissions=['Ask me first','Read only','Just do it']
export const efforts=['Auto','Low','Medium','High']
on('hire',()=>{
  const form=dialog('Hire an agent',`<textarea name="purpose" aria-label="Describe the job" placeholder="Describe the job, the way you’d tell a person" required maxlength="1800" autofocus></textarea>
    <div class="flex wrap hire-examples">${presets.map(job=>button(h(job),'job-example',job,'quiet')).join('')}</div>
    ${footer('Draft','Not now','disabled')}`,{
    width:582,cls:'hire-prompt',header:false,
    submit:async({purpose},box)=>{
      const index=presets.indexOf(purpose)
      const template=s.catalog.agents.find(a=>a.name===presetTemplates[index])
      if(template){
        editor({...listed(template),purpose,note:'This is the ready-made '+template.name+' agent.'},'',findSchedule(purpose))
        return
      }
      const primary=$('[type=submit]',box)
      primary.textContent='Drafting…'
      let made={}, why='No model is chosen.'
      try{made=await api(path()+'/draft-agent',{sentence:purpose.trim()})}
      catch(error){why=error.message}
      // Closed while the model was writing, so nothing opens.
      if(!box.isConnected)return false
      if(made.draft) editor(fromDraft(made,purpose),'',made.draft.schedules.length?null:findSchedule(purpose))
      else{
        const schedule=findSchedule(purpose)
        const task=schedule?.task||purpose.trim()
        const name=task.split(/[.!?\n]/)[0].split(' ').slice(0,4).join(' ').slice(0,56)
        editor({name,title:'Specialist',purpose,instructions:task,
          note:'This draft was made without a model. '+why},'',schedule)
      }
      return false
    }
  })
  form.oninput=()=>{
    const valid=form.elements.purpose.value.trim()
    $('[type=submit]',form).disabled=!valid
    $('.hire-examples',form).hidden=!!valid
  }
})
on('job-example',key=>{
  const input=$('#dialog textarea')
  input.value=key
  input.dispatchEvent(new Event('input',{bubbles:true}))
  input.focus()
})
/** A ready-made agent as the hire sheet starts it: its own job, rules and least access. */
function listed(template){
  const access=app=>(template.write||[]).includes(app)?'ask':'read'
  return {...template,instructions:template.job,rules:(template.rules||[]).join('\n'),
    apps:(template.apps||[]).map(name=>({name,access:access(name)})),
    stops:(template.stops||[]).map(text=>({text,on:true})),schedules:template.time?[template.time]:[]}
}
function fromDraft({draft,model},sentence){
  const left=draft.dropped.length?' Left out because Mercury does not have it: '+draft.dropped.join(', ')+'.':''
  return {...draft,instructions:sentence.trim(),rules:draft.rules.join('\n'),
    purpose:draft.purpose||sentence.trim(),stops:draft.stops.map(text=>({text,on:true})),
    tools:draft.tools.length?draft.tools:undefined,
    note:'Drafted by '+model+'. Check it before you hire.'+left}
}
function proposal({settings}){
  const zone=s.ws.personal.zone
  const when=cadence({...settings,zone:zone==='Automatic'?Intl.DateTimeFormat().resolvedOptions().timeZone:zone})
  return `<div class="stack"><strong>Schedule</strong>${checkbox('schedule','Review after hiring · '+h(when),true)}
    <small>Nothing is scheduled until you check it and create it.</small></div>`
}
function agentForm(spec,edit,schedule) {
  const lead=spec.lead, canShare=s.ws.admin && !lead
  const look=`<div class="face-grid" role="group" aria-label="Choose a face">${s.catalog.faces.filter(k=>k!=='orbit').map(k=>
    `<label title="${k}"><input type="radio" name="face" value="${k}" aria-label="${h(k)}" ${checked(k===(spec.face||'star'))}>${face(k,28)}</label>`).join('')}</div>`
  return `${spec.note?`<p class="dialog-hint" role="note">${h(spec.note)}</p>`:''}
    ${!lead?look+field('name','Name',spec.name,'required maxlength="64" autofocus'):''}
    ${field('title','Title',spec.title,'maxlength="90"')}
    ${area('purpose','Job',spec.purpose,'maxlength="1800" required rows="3"')}
    <div class="field-row">${select('location','Runs on',['Local'],'Local')}${select('model','Model',s.session.capabilities.models,spec.model||s.ws.workspace.model)}</div>
    <div class="field-row">${select('effort','Thinking',efforts,spec.effort||s.ws.workspace.effort)}${select('permission','Permission',permissions,spec.permission)}</div>
    ${!lead&&canShare?select('scope','Who can use it',[['private','Just me'],['workspace','Workspace']],spec.scope):''}
    ${select('reports','Reports to',[['','No manager'],...s.ws.members.map(m=>[m.address,m.name])],spec.reports)}
    <small>Owner · ${h(spec.owner||s.ws.actor)}. Sharing exposes instructions and rules to workspace members. Conversations stay separate.</small>
    ${area('instructions','Instructions',spec.instructions,'rows="5" maxlength="50000"')}
    ${area('rules','Rules',spec.rules,'rows="3" maxlength="10000"')}
    <p class="dialog-hint">Instructions and rules are passed to a configured local chat model. Built-in local tools use their own fixed operations.</p>
    <div class="stack"><strong>What it can use</strong><div class="field-row">${tools.map(t=>checkbox('tools',h(t),!spec.tools||spec.tools.includes(t),t)).join('')}
      ${checkbox('tools','Browser',!!spec.tools?.includes('Browser'),'Browser')}
      ${checkbox('tools','Change files on this Mac, with your approval',!!spec.tools?.includes('Computer'),'Computer')}</div>
      <small>Browser reads public text from websites enabled on this server, only when you request it with /browse.</small></div>
    ${lead?'':briefingFields(spec)}
    ${schedule?proposal(schedule):''}
    ${footer(edit?'Save':'Hire')}`
}
export function editor(spec={},template='',schedule) {
  const edit=!!spec.id
  dialog(edit?'Edit '+spec.name:'Hire an agent',agentForm(spec,edit,schedule),{
    width:576,cls:'side-sheet',
    submit:async(values,form)=>{
      values.tools=new FormData(form).getAll('tools')
      const review=values.schedule&&schedule
      delete values.schedule
      if(!spec.lead)readBriefing(values,form,spec)
      const a=edit?await action('agent.change',{...rev(spec),changes:values}):
        await action('agent.hire',{...values,template})
      if(edit) return toast('Agent updated')
      if(!review||window.mercuryCompanion) return navigate('agents/'+a.id)
      // The route change closes dialogs, so the review opens after it.
      await new Promise(resolve=>{
        window.addEventListener('hashchange',resolve,{once:true})
        navigate('agents/'+a.id)
      })
      scheduleEditor({thread:mainThread(a.id).id,prompt:review.task,name:review.task.slice(0,80),parsed:review.settings})
    }
  })
}
on('agent-edit',id=>editor(get(id)))
on('agent-template',key=>{
  const template=s.catalog.agents.find(a=>a.name===key)
  editor({...listed(template),purpose:template.purpose},template.name)
})
on('agent-details',id=>{
  const a=get(id)
  const imported=all('agentImport').find(item=>item.roles.some(role=>role.agent===a.id))
  dialog('How '+a.name+' works',`<div class="line"><div class="flex">${face(a,38)}<div><h3>${h(a.name)}</h3><small>${h(a.title)}</small></div></div>
    ${mine(a)&&!a.archived?button('Edit','agent-edit',a.id,'btn'):''}</div>
    <p>${h(a.purpose)}</p>
    ${[['Instructions',a.instructions],['Rules',a.rules],
      ['Stops and asks before',(a.stops||[]).filter(stop=>stop.on).map(stop=>stop.text).join('\n')],
      ['Apps',(a.apps||[]).map(use=>use.name+' · '+(levels.find(([key])=>key===use.access)?.[1]||use.access)).join('\n')],
      ['Reads first',(a.references||[]).map(id=>get(id)?.name||'A removed or private page').join('\n')],['Tools',a.tools.map(t=>t==='Computer'?'Change files on this Mac':t).join(', ')],['Model',a.model],['Reports to',a.reports],['Owner',a.owner],['Sharing',a.scope==='workspace'?'Workspace':'Just me']].filter(([,v])=>v).map(([label,v])=>`<div><small>${label}</small><p class="prewrap">${h(v)}</p></div>`).join('')}
    ${mine(a)&&!a.lead?button('Share a copy','agent-share',a.id,'btn'):''}
    ${imported?button('Import summary','import-summary',imported.id,'btn'):''}
    ${mine(a)?button('History','history',a.id,'btn'):''}
    ${!a.lead&&mine(a)?button(a.archived?'Restore':'Archive…','archive',a.id,'quiet'):''}`,{form:false,cls:'side-sheet',width:480})
})
on('archive',id=>{
  const a=get(id)
  confirmAction(a.archived?'Restore '+a.name+'?':'Archive '+a.name+'?',a.archived?
    'You can resume paused schedules individually.':'This stops outstanding work and pauses schedules. You can restore this agent in Marketplace.',
    a.archived?'Restore':'Archive',async()=>{
      await action('agent.archive',{...rev(a),archived:!a.archived})
      if(!a.archived && s.page==='agents')navigate('marketplace/yours')
    },!a.archived)
})
on('agent-share',id=>{
  const a=get(id)
  const spec=Object.fromEntries(['name','face','title','purpose','instructions','rules'].map(k=>[k,clean(a[k])]))
  const content=JSON.stringify(spec,null,2)
  const warning=/(?:@|key|token|secret|password)/i.test(content)||s.ws.members.some(m=>m.name.length>3&&content.includes(m.name))
  dialog('Share a copy',`<p class="dialog-hint">Review the export before sharing. Chats, files, models, connections, private skills and memory are excluded. There are no public links.</p>
    ${content.includes('[sensitive line removed]')?'<p>Sensitive lines were removed from this copy.</p>':''}
    ${warning?'<p class="danger">Check for names, addresses and sensitive instructions before downloading.</p>':''}
    <pre>${h(content)}</pre>${footer('Download copy')}`,{width:540,submit:()=>download('agent.json',content,'application/json')})
})
