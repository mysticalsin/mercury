import {ValidationError} from './validation.js'
import {readSkill,shareable,unhide,hiddenNote} from './import-reader.js'
import {api} from './api.js'
import {s,get,all,mine,agents,navigate,action,draw,path} from './state.js'
import {icon,face} from './icons.js'
import {$,$$,on,h,button,ib,segment,dialog,dismiss,field,area,select,checkbox,checked,disabled,footer,confirmAction,rev,toast,guard,choices} from './ui.js'

export const selectedSkill=key=>get(key)||{id:key,name:key,instructions:s.catalog.skills[key],...s.catalog.skillNotes?.[key],
  scope:'workspace',builtin:true}
export const activeSkill=key=>all('activation').some(v=>v.key===key&&v.enabled)
const canChange=item=>item.scope==='workspace'?s.ws.admin:mine(item)
export const slug=name=>name.toLowerCase().replace(/[^\p{L}\p{N}_]+/gu,'-').replace(/^-|-$/g,'')
export function catalogSkills(){
  return [...Object.keys(s.catalog.skills).map(selectedSkill),...all('skill')]
}
const toggle=(label,on,cmd,value,allow=true)=>button('<i></i>',cmd,value,'switch',`role="switch" aria-label="${h(label)}" aria-checked="${on}" ${disabled(!allow)}`)
function switchFor(item){
  return toggle(item.name,activeSkill(item.id),'skill-toggle',item.id,canChange(item))
}
function assignment(a,item){
  const on=a.skills.includes(item.id)
  const can=mine(a)&&!a.archived&&(on||activeSkill(item.id)&&!(a.scope==='workspace'&&item.scope==='private'))
  return toggle(item.name+' for '+a.name,on,'agent-skill',a.id+'|'+item.id,can)
}
export function skillRail(a){
  const list=catalogSkills().filter(k=>a.skills.includes(k.id)||activeSkill(k.id)&&(k.scope==='workspace'||a.scope==='private'))
  return list.map(item=>`<div class="line skill-rail-item">
    ${button(icon('WandSparkles')+`<span class="clip">${h(item.name)}</span>`,'skill',item.id,'quiet')}
    ${assignment(a,item)}</div>`).join('')
}
export function skillCard(item){
  const a=get(s.filters.skillTarget)
  const offered=item.builtin?'Built-in':item.scope==='workspace'?'Workspace':'Personal'
  const count=agents().filter(v=>v.skills.includes(item.id)).length
  return `<article class="market-card market-skill">
    <div class="line">${button(icon('WandSparkles',20)+`<span><small>${offered}</small><b>${h(item.name)}</b></span>`,'skill',item.id,'market-title')}${switchFor(item)}</div>
    <p>${h(item.when||item.instructions)}</p>
    <footer class="line">
      ${button('Details '+icon('ArrowRight',14),'skill',item.id,'link')}
      ${a?`<span class="flex">${face(a,18)}${assignment(a,item)}</span>`:`<small>${count?count+(count===1?' agent':' agents'):'Unassigned'}</small>`}
    </footer>
  </article>`
}
on('skill-market',key=>{
  s.filters.skillTarget=key
  delete s.filters.market
  navigate('marketplace/skills')
})
function detail(id){
  const item=selectedSkill(id),on=activeSkill(id)
  const label=item.builtin?'Built-in':item.scope==='workspace'?'Workspace':'Personal'
  const list=agents().filter(a=>mine(a)&&(item.scope==='workspace'||a.scope==='private'))
  const revenue=item.builtin&&item.name==='Revenue report'
  dialog(item.name,`
    <div class="line"><div class="flex">${icon('WandSparkles')}${label}</div>${switchFor(item)}</div>
    ${item.when?`<div><small>When to use it</small><p>${h(item.when)}</p></div>`:''}
    ${item.tools?.length?`<div><small>Tools it needs</small><p>${h(item.tools.join(', '))}</p></div>`:''}
    <p class="prewrap">${h(item.instructions)}</p>
    <p class="dialog-hint">Use <code>/${h(slug(item.name))}</code> or choose Use a skill in chat.
      ${revenue?'This skill reads a file you attach, not Stripe. Attach a CSV with amount, currency and status (paid, open, failed, refunded). Add account for rankings and date (YYYY-MM-DD) for monthly reports. Try <code>/revenue-report for October</code>. For recurring revenue attach a separate CSV with month (YYYY-MM), account, currency and mrr. Include zeroes for inactive accounts and the previous month to compare.':'Instruction skills need a chat model.'}</p>
    ${item.scope==='workspace'&&!s.ws.admin?'<p class="dialog-hint">An admin controls this workspace skill.</p>':''}
    <h3>Agents</h3>
    ${!on?'<small>Switch the skill on before assigning it.</small>':''}
    <div class="stack skill-assignments">${list.map(a=>`<div class="line"><span class="flex">${face(a,22)} ${h(a.name)}</span>${assignment(a,item)}</div>`).join('')}</div>
    ${item.builtin?button('Create a personal copy','new-skill',id,'btn'):mine(item)?`<div class="flex wrap">
      ${button('Edit','skill-edit',id,'btn')}${button('Earlier versions','history',id,'quiet')}<div class="fill"></div>
      ${button('Remove','skill-remove',id,'quiet danger')}</div>`:''}`,{form:false,width:510,cls:'side-sheet skill-detail'})
}
on('skill',detail)
async function toggleAndReturn(id,el,call){
  el.disabled=true
  const target=$('#dialog.skill-detail[open] .dialog-body')
  try{
    await call()
    if(target?.isConnected) {
      detail(id)
      $$('#dialog .switch').find(input=>input.dataset.key===el.dataset.key)?.focus({preventScroll:true})
    }
  }finally{if(el.isConnected) el.disabled=false}
}
on('skill-toggle',(id,el)=>{
  const previous=activeSkill(id)
  return toggleAndReturn(id,el,()=>action('skill.set',{key:id,enabled:!previous,previous}))
})
on('agent-skill',(key,el)=>{
  const [agent,id]=key.split('|'),a=get(agent)
  const skills=a.skills.includes(id)?a.skills.filter(v=>v!==id):[...a.skills,id]
  return toggleAndReturn(id,el,()=>action('agent.change',{...rev(a),changes:{skills}}))
})
function edit(item,asCopy=false,then=detail,note=''){
  const existing=item.id && !asCopy
  const scope=existing?item.scope:'private'
  const model=all('agent').find(a=>a.lead)?.model
  const drafting=!existing&&!item.name&&model&&model!=='Local tools'
  const form=dialog(existing?'Edit skill':'New skill',`
    ${note?`<p role="status">${h(note)}</p>`:''}
    ${drafting?`${field('sentence','Describe it in one sentence','','maxlength="600"')}
      <div class="flex wrap">${button('Draft it','skill-draft','','btn')}<small>${h(model)} drafts it. You review it before saving.</small></div>`:''}
    ${field('name','Name',item.name,'maxlength="80" required autofocus')}
    ${field('when','When to use it',item.when,'maxlength="300"')}
    <fieldset><legend>Tools it needs</legend>
      ${shareable.map(tool=>checkbox('tool',tool,!!item.tools?.includes(tool),tool)).join('')}</fieldset>
    ${area('instructions','Steps and instructions',item.instructions,'rows="14" maxlength="50000" required')}
    ${s.ws.admin&&!existing?select('scope','Visible to',[['private','Just me'],['workspace','Workspace']],scope):''}
    <p class="dialog-hint">Instructions are stored as text. Review confidential details before saving. Saving a new skill switches it on.</p>
    ${footer(existing?'Save changes':'Add skill')}`,{
    width:588,submit:async (values,form)=>{
      const {sentence,tool,...fields}=values
      const tools=$$('input[name="tool"]:checked',form).map(input=>input.value)
      const itemSaved=await action('skill.save',{scope,...fields,tools,...(existing?rev(item):{})})
      then(itemSaved.id)
    }})
  return form
}
on('skill-draft',async(_,el)=>{
  const form=el.form
  const sentence=form.elements.sentence.value.trim()
  if(sentence.length<8)throw new ValidationError('Describe the skill in one sentence.')
  el.disabled=true
  el.textContent='Drafting…'
  try{
    const made=await api(path()+'/skill-draft',{sentence})
    if(!form.isConnected)return
    for(const key of ['name','when','instructions'])form.elements[key].value=made[key]
    for(const input of $$('input[name="tool"]',form))input.checked=made.tools.includes(input.value)
  }finally{
    el.disabled=false
    el.textContent='Draft it'
  }
})
on('new-skill',key=>edit(key?selectedSkill(key):{},true))
/** A skill from elsewhere, shown in full before it is saved. */
export const reviewSkill=(name,instructions)=>{
  const report={hidden:0}
  const item={name:unhide(name,report),instructions:unhide(instructions,report)}
  return edit(item,false,undefined,report.hidden?hiddenNote(report.hidden):'')
}
on('skill-edit',key=>edit(get(key)))
on('skill-remove',key=>{
  const item=get(key)
  confirmAction('Remove '+item.name+'?', 'This deletes the instructions and version history. Turn it off for all assigned agents first.','Remove',()=>action('skill.remove',rev(item)),true)
})
// One skill at a time: each is shown in full and added only when the person adds it.
function review(queue,total,failed,over){
  const next=queue.shift()
  if(!next){
    if(failed.length)toast('Not read: '+failed.join(', '),true)
    return
  }
  const cut=over.length?`. Only the first ${total} of ${total+over.length} are shown. Bring these in a second go: ${over.join(', ')}`:''
  const said=[total>1?`Skill ${total-queue.length} of ${total}${cut}`:'',next.hidden?hiddenNote(next.hidden):'']
  edit(next,false,id=>queue.length||failed.length?review(queue,total,failed,over):detail(id),
    said.filter(Boolean).join('. '))
}
async function readSkills(chosen){
  const files=chosen.filter(file=>file.name.toLowerCase().endsWith('.md')&&
    (chosen.length===1||!file.webkitRelativePath||/(^|\/)skill\.md$/i.test(file.webkitRelativePath)))
  if(!files.length)throw new ValidationError('Choose a Markdown file, or a folder that holds SKILL.md files.')
  const found=[],failed=[]
  for(const file of files.slice(0,25)){
    const name=file.webkitRelativePath||file.name
    try{
      if(file.size>200000)throw new ValidationError('Choose a Markdown file under 200 KB.')
      const text=new TextDecoder('utf-8',{fatal:true}).decode(await file.arrayBuffer())
      found.push(readSkill(name,text))
    }catch(error){
      if(files.length===1)throw new ValidationError(error instanceof ValidationError?error.message:
        'Use UTF-8 skill instructions without sensitive files.')
      failed.push(name)
    }
  }
  if(!found.length)throw new ValidationError('None of these files could be read as a skill.')
  return {found,failed,over:files.slice(25).map(file=>file.webkitRelativePath||file.name)}
}
on('import-skill',()=>{
  dialog('Import skills',`
    <label class="field">Choose SKILL.md files<input type="file" name="files" accept=".md" multiple></label>
    <label class="field">Or a folder of skills<input type="file" name="folder" webkitdirectory></label>
    <p class="dialog-hint">Only the Markdown files are read. Review each in full before adding it. Scripts and tools they mention are not brought over.</p>
    ${footer('Review')}`,{submit:async (v,form)=>{
      const chosen=$$('input[type="file"]',form).flatMap(input=>Array.from(input.files))
      const {found,failed,over}=await readSkills(chosen)
      if(form.isConnected)review(found,found.length,failed,over)
    }})
})
