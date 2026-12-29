import {s,get,mine,action} from './state.js'
import {$,$$,on,h,dialog,footer,rev,disabled,button,segment} from './ui.js'
import {icon} from './icons.js'
import {findModels} from './models.js'
import {offers,outUntil,limitLines,when} from './model-card.js'
import {onServer,runsTheCompany,here} from '../place.ts'

const BUILT_IN='Local tools'
const GROUPS=[['mac','On this Mac'],['key','Your key'],['plan','Your plan'],['server','Another computer'],['other','Other models']]
// A model that was not looked up counts as local only when Ollama does not name it a cloud model.
export const payer=label=>offers()[label]?.payer||(label.startsWith('Ollama · ')&&!/[-:]cloud$/.test(label)?'mac':'other')
// Keep the provider in the stored value, but put the distinguishing model name first.
const display=name=>{
  const at=name.indexOf(' · ')
  return at<0?name:name.slice(at+3)+' · '+name.slice(0,at)
}
export function describe(label){
  if(label===BUILT_IN)return 'No AI model. Searches your notes and runs commands that start with /.'
  const provider=label.split(' · ')[0], offer=offers()[label]
  const where={
    mac:'Runs on '+(onServer()?'this server':'this Mac')+' through '+provider+'.',
    key:'Sent to '+provider+' and billed to your key.',
    plan:'Runs through '+provider+', which sends it to its maker and counts it against your plan.',
    server:'Sent to '+provider+' on another computer.',
    other:'From '+provider+'.'
  }[payer(label)]
  return [display(label)+'.',where,offer?.images?'Can see pictures.':'',...limitLines(label)].filter(Boolean).join(' ')
}

// Configured choices do not imply a live connection. Availability is checked
// separately in Models and keys, with no prompt or chat history sent.
on('model',key=>{
  const [type,id]=key.split('|')
  const obj=get(id), thread=type==='thread'
  const title=thread?'Model for this chat':'Model for '+obj.name
  const can=thread && obj.room?
    mine(get(obj.room)) || (obj.type!=='main' && mine(obj)):mine(obj)
  const own=thread&&get(obj.target)
  let choices=s.session.capabilities.models
  let value=obj.model, effort=obj.effort||''
  const expanded=new Set()
  const currentAvailable=!value || choices.includes(value)
  const detail=thread?'A chat selection takes priority over the agent’s default. Applies from the next run.':
    'Choose this agent’s model. A chat’s own pick still wins. Applies from its next run.'
  const changed=()=>value!==obj.model||thread&&effort!==(obj.effort||'')
  const form=dialog(title,`<p class="dialog-hint">${detail}</p>
    ${can?'':'<p class="dialog-hint">Only the owner can change this selection.</p>'}
    ${currentAvailable?'':`<p role="status" class="form-error">${h(value)} is no longer set up on ${here()}. Select another model.</p>`}
    <label class="search-field">${icon('Search',14)}<input autofocus placeholder="Search models" aria-label="Search models" type="search" aria-controls="model-choices"></label>
    <div class="models" id="model-choices" role="group" aria-label="Configured models"></div>
    <span role="status" class="sr"></span>
    ${runsTheCompany()?`<div class="models-foot">${button('Add a model','go','settings/plans','quiet')}</div>`:
      '<p class="dialog-hint">The owner of the server chooses which models there are.</p>'}
    ${footer('Save','Cancel','disabled')}`,{
      width:386,cls:'model-picker',showClose:false,
      submit:()=>action(type+'.change',{...rev(obj),changes:{model:value,...(thread&&effort!==(obj.effort||'')?{effort}:{})}})
    })
  const area=$('.models',form), input=$('input',form), status=$('.sr[role=status]',form)
  // The depth of thought belongs under the chosen model, for this chat only.
  const depth=name=>{
    const model=name||own?.model
    if(!thread||obj.type==='page'||value!==name||!offers()[model]?.effort)return ''
    return `<div class="model-depth"><small>Thinking in this chat</small>
      ${segment([['','Usual'],'Low','Medium','High'],effort,'model-depth','Thinking depth for this chat')}</div>`
  }
  const choice=(name,label,hint)=>{
    const back=outUntil(name)
    return `<button type="button" data-model="${h(name)}" aria-pressed="${value===name}" class="menu-item" title="${h(hint)}" ${disabled(!can||back)}>
      <span class="clip">${h(label)}</span>${back?`<small>Returns ${h(when(back))}</small>`:''}${value===name?icon('Check',14):''}</button>${depth(name)}`
  }
  const update=()=>{
    const query=input.value.trim().toLowerCase()
    const found=item=>item.toLowerCase().includes(query)||display(item).toLowerCase().includes(query)
    const models=choices.filter(item=>item!==BUILT_IN)
    const matches=models.filter(found)
    const builtIn=choices.includes(BUILT_IN)&&found(BUILT_IN)
    let shown=0
    const groups=GROUPS.map(([key,name])=>{
      const heading=key==='mac'&&onServer()?'On the server':name
      const all=matches.filter(item=>payer(item)===key)
      if(!all.length)return ''
      const open=expanded.has(key)
      const rows=open||query?all:all.slice(0,3)
      // A selection made through search must still be visible after clearing it.
      if(!open&&!query&&all.includes(value)&&!rows.includes(value))rows[rows.length-1]=value
      shown+=rows.length
      return `<div class="line" role="heading" aria-level="3">${h(heading)}</div>
        ${rows.map(name=>choice(name,display(name),describe(name))).join('')}
        ${!query&&all.length>3?`<button type="button" class="quiet" data-expand="${key}" aria-expanded="${open}">${open?'Show fewer':'Show all '+all.length} ${icon(open?'ChevronUp':'ChevronDown',12)}</button>`:''}`
    }).join('')
    area.innerHTML=`${thread&&!query?choice('','Agent default','Whatever the agent is set to.'):''}
      ${builtIn?choice(BUILT_IN,BUILT_IN,describe(BUILT_IN)):''}
      ${groups}${!groups&&!builtIn?'<p class="no-model">No matching models</p>':''}`
    const count=matches.length+(builtIn?1:0)
    status.textContent=query?(count===1?'1 model matches':count+' models match'):shown+' of '+models.length+' models shown'
    $('[type=submit]',form).disabled=!can || !changed()
  }
  area.onclick=e=>{
    const model=e.target.closest('[data-model]')
    const expand=e.target.closest('[data-expand]')
    const level=e.target.closest('[data-cmd=model-depth]')
    if(model){
      if(value!==model.dataset.model)effort=obj.effort||''
      value=model.dataset.model
    }else if(expand){
      const key=expand.dataset.expand
      if(!expanded.delete(key))expanded.add(key)
    }else if(level)effort=level.dataset.key
    else return
    update()
    const next=expand?$(`[data-expand="${expand.dataset.expand}"]`,area):
      level?$(`[data-cmd=model-depth][data-key="${effort}"]`,area):$$('[data-model]',area).find(b=>b.dataset.model===value)
    next?.focus({preventScroll:true})
  }
  form.onkeydown=e=>{
    if(e.metaKey||e.ctrlKey||e.altKey||e.shiftKey||e.isComposing)return
    if(e.key==='Escape' && input.value){
      e.preventDefault()
      input.value=''
      input.focus()
      update()
      return
    }
    if(!['ArrowDown','ArrowUp'].includes(e.key))return
    const targets=[input,...$$('[data-model]:enabled,[data-expand]',area)]
    const from=targets.indexOf(e.target)
    if(from<0)return
    e.preventDefault()
    targets[(from+(e.key==='ArrowUp'?-1:1)+targets.length)%targets.length].focus()
  }
  input.oninput=()=>{area.scrollTop=0;update()}
  update()
  const before=JSON.stringify([choices,offers()])
  findModels().then(()=>{
    if(!form.isConnected || JSON.stringify([s.session.capabilities.models,offers()])===before)return
    const held=area.contains(document.activeElement)
    choices=s.session.capabilities.models
    update()
    if(held)input.focus({preventScroll:true})
  }).catch(()=>{})
})
// The choice itself is read by the menu's own click handler.
on('model-depth',()=>{})
