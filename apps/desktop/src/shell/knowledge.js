import {sendButton} from './company-send.js'
import {locate,takeMark} from '../mark.ts'
import {showReaders} from './readers.js'
import {promiseStatus} from './todos.js'
import {readingButton,byline} from './transcription.js'
import {ValidationError} from './validation.js'
import {s,get,mine,action,all,who,agents,afterDraw} from './state.js'
import {refreshControls} from './websites.js'
import {icon,face} from './icons.js'
import {$,h,button,ib,on,fire,dialog,dismiss,field,area,rev,date,clock,select,footer,confirmAction,disabled,toast,choices,guard} from './ui.js'
import {teamButton} from './team-share.js'
import {known,pending,knowledgeLine,mayManage,mayReview,sourceIcons,areas,summary,line} from './brain-data.js'
import {audience,readAudience,wireAudience,scopeLabel,readRecord} from './records.js'
import {goneSection,rivalCard} from './brain-files.js'

// Words another program wrote or changed say so wherever they are judged.
function origin(item){
  if(!item.outside) return ''
  return `<p role="status" class="danger">First written by ${h(item.outside)}, outside Mercury.${
    item.state==='pending'?' Read all of it before you keep it.':''}</p>`
}
const status=k=>get(k.source)?.enabled?k.state:'Source disabled'
const editButton=k=>button(icon('Pencil',14)+'Edit','knowledge-edit',k.id,'btn')
function reviewButtons(item){
  if(!mayReview(item)) return '<small>Waiting for a reviewer</small>'
  const choice=(label,decision,cls,can=true)=>button(label,'knowledge-review',[item.id,item.version,decision].join('|'),cls,disabled(!can))
  return `<div class="flex wrap end review-actions">
    ${item.state!=='rejected'?choice('Not right','rejected','quiet'):''}
    ${editButton(item)}
    ${item.state!=='approved'?choice('Keep it','approved','primary',item.text.trim()&&get(item.source)?.enabled):''}
  </div>`
}
function reason(k){
  if(!get(k.source)?.enabled) return '<small>Enable this source for use in the Brain.</small>'
  if(!k.text.trim()){
    const src=get(k.source),file=get(src?.artifact)
    const retry=file?.type==='Documents'&&k.state==='pending'&&mayManage(k)
    return `<div class="stack">
      ${src?.notice?`<small>${h(src.notice)}</small>`:''}
      ${src?.attempts?`<small>Checked ${date(src.checked)} · ${clock(src.checked)} · ${src.attempts} ${src.attempts===1?'retry':'retries'}</small>`:''}
      <small>Add a description or readable text before keeping this item.</small>
      <div class="flex wrap">${retry?button('Retry','retry-brain-file',k.id+'|'+k.version,'btn'):''}
      ${mayManage(k)?readingButton(k,file):''}
      ${file?button('Open original','preview',file.id,'quiet'):''}</div></div>`
  }
  return ''
}
export function review(){
  const items=pending().sort((a,b)=>Number(!!mayReview(b))-Number(!!mayReview(a))||b.updated-a.updated)
  const rejected=all('knowledge').filter(k=>k.state==='rejected')
  const card=k=>rivalCard(k)||`<article class="review-card card stack">
    <div class="line">${button(h(k.title),'knowledge',k.id,'link')}<span class="pill">${h(k.area)}</span></div>
    ${origin(k)}
    <p>${h(k.text.slice(0,540))}${k.text.length>540?'…':''}</p>
    <div class="flex wrap">${button(icon('BookOpen',14)+h(get(k.source)?.title),'source',k.source,'link')}
      <small>${date(k.updated)} · ${h(scopeLabel(k))}</small></div>
    ${reason(k)}${reviewButtons(k)}
  </article>`
  return `<div class="brain-upkeep">${summary('To review','Things the Brain picked up but won’t use until you say so.')}
    ${goneSection()}
    ${items.length?items.slice(0,50).map(card).join(''):goneSection()?'':'<p class="upkeep-empty">All caught up. New things to check land here.</p>'}
    ${items.length>50?`<p>${items.length-50} more after this group.</p>`:''}
    ${deleted()}
    ${rejected.length?`<details class="rejected"><summary>Not right · ${rejected.length}</summary>${rejected.map(knowledgeLine).join('')}</details>`:''}
    </div>`
}
function deleted(){
  const gone=all('deletedKnowledge')
  if(!gone.length)return ''
  return `<details class="rejected"><summary>Deleted · ${gone.length}</summary>
    <p class="muted">Deleted shared knowledge can be restored for 30 days.</p>
    ${gone.map(k=>`<div class="line"><span class="fill"><b class="clip">${h(k.title)}</b><small>${h(k.area)} · until ${date(k.until)}</small></span>
      ${button('Restore','knowledge-restore',k.id,'btn')}</div>`).join('')}</details>`
}
on('knowledge-restore',async id=>{
  await action('brain.restore',{id})
  toast('Restored')
})
function contact(k){
  if(k.area!=='People')return ''
  if(mayManage(k))return select('handler','Agent that handles contact',
    [['','No one yet'],...agents().map(a=>[a.id,a.name])],k.handledBy||'')
  const by=get(k.handledBy)
  return by?`<p>${h(by.name)} handles contact with this person.</p>`:''
}
document.addEventListener('change',guard(async event=>{
  if(!event.target.matches('#dialog select[name="handler"]'))return
  const k=get($('#dialog [data-knowledge-id]')?.dataset.knowledgeId)
  if(!k)return
  await action('brain.handler',{...rev(k),agent:event.target.value})
  await fire('knowledge',k.id)
}))
// Asked once for a file that says "I will": only the person knows whether those are their words.
const firstPerson=/(^|[^\p{L}])(i will|i['’]ll|we will|we['’]ll|i promised?|je vais|nous allons|je m['’]engage)(?!\p{L})/iu
const writer=(k,src)=>src?.type==='File'&&mine(k)&&!k.askedWriter&&firstPerson.test(k.text)?`<div class="line card"><span>Did you write this? If so, what it says you will do counts as your promise.</span>
  <span class="flex">${button('Yes, I wrote it','knowledge-wrote',k.id+'|1','btn')}${button('No','knowledge-wrote',k.id+'|','quiet')}</span></div>`:''
on('knowledge-wrote',async key=>{
  const [id,yes]=key.split('|')
  await action('brain.wrote',{...rev(get(id)),wrote:!!yes})
  await fire('knowledge',id)
})
function reviewTag(k) {
  return k.reviewed?`<small>${h(k.state)} by ${h(who(k.reviewer))} · ${date(k.reviewed)} at ${clock(k.reviewed)}</small>`:''
}
function metadata(k) {
  return `<div class="flex wrap"><span class="pill">${h(scopeLabel(k))}</span>
    ${k.agent?`<span class="pill">${get(k.agent)?face(get(k.agent),15):''}${h(get(k.agent)?.name||'Restricted agent')}</span>`:''}
    <small>${h(who(k.owner))} · ${date(k.created)} · ${clock(k.created)}</small>
    </div>`
}
const stamp=k=>`<span data-knowledge-id="${k.id}" data-version="${k.version}" hidden></span>`
afterDraw(()=>{
  const marker=$('#dialog[open] [data-knowledge-id]')
  if(marker && !get(marker.dataset.knowledgeId)){
    dismiss()
    toast('This record is no longer available.',true)
  }
})
// The passage a citation stands on is marked in the text: by its words, or by where it stood in this
// version. A citation keeps the place, never a copy of the words.
function copy(k,passage,span) {
  const [version,start,end]=(span||'').split(':').map(Number), letters=Array.from(k.text)
  const words=passage||(version===k.version&&end>start?letters.slice(start,end).join(''):'')
  const at=words&&locate(k.text,words)
  return at?h(k.text.slice(0,at[0]))+'<mark>'+h(k.text.slice(at[0],at[1]))+'</mark>'+h(k.text.slice(at[1])):h(k.text)
}
on('knowledge',(key,el)=>{
  const passage=takeMark(key)
  const k=get(key)
  // Ask reads every workspace of a person, this screen holds one.
  if(!k) throw new ValidationError('This item is not in this workspace, or is no longer there.')
  const src=get(k.source)
  const category=[k.area,k.slot].filter(Boolean).join(' › ')
  dialog(k.title,`${stamp(k)}
    <div class="line">${button(icon(areas[k.area].icon)+h(category),'go','brain/'+k.area.toLowerCase(),'link')}<span class="pill">${h(status(k))}</span></div>
    ${k.description?`<p class="muted">${h(k.description)}</p>`:''}
    ${origin(k)}
    <p class="knowledge-copy">${copy(k,passage,el?.dataset?.span)}</p>
    ${reason(k)}${reviewTag(k)}${src?byline(src):''}
    ${writer(k,src)}
    ${metadata(k)}
    ${contact(k)}
    ${promiseStatus(k)}
    ${get(k.drawnFrom)?line(sourceIcons[get(k.drawnFrom).type],get(k.drawnFrom).title,'This line was drawn from it','source',k.drawnFrom,icon('ChevronRight')):''}
    ${src?line(sourceIcons[src.type],src.title,'Source · '+src.type,'source',src.id,icon('ChevronRight')):''}
    ${reviewButtons(k)}
    <div data-readers="${h(k.id)}"></div>
    ${mine(k)||mayManage(k)?`<div class="line">
      ${mine(k)?button('Earlier versions','history',k.id,'quiet')+teamButton(k,'quiet'):''}
      ${src&&mine(src)&&mayManage(src)&&!src.room&&!src.site&&!src.folder?button('Who can see this','source-access',src.id,'quiet'):''}${sendButton('brain',k.id,'quiet')}
      ${mayManage(k)?button(k.area==='People'?'Forget':'Delete','knowledge-delete',k.id,'quiet danger'):''}</div>`:''}`,
    {form:false,cls:'side-sheet knowledge-record',width:576})
  return showReaders(k.id)
})
on('knowledge-review',async key=>{
  const [id,version,decision]=key.split('|')
  await action('brain.review',{id,version:+version,decision})
  if($('#dialog[open] [data-knowledge-id]')?.dataset.knowledgeId===id) dismiss()
  toast(decision==='approved'?'Kept in the Brain':'Marked not right')
})
on('retry-brain-file',async(key,el)=>{
  const [id,version]=key.split('|')
  el.disabled=true
  try{
    const updated=await action('brain.retry-file',{id,version:+version})
    if($('#dialog[open] [data-knowledge-id]')?.dataset.knowledgeId===id)await fire('knowledge',id)
    toast(updated.text?'Readable text recovered. Review it before use.':'The file still has no readable text. Add a description.')
  }finally{el.disabled=false}
})
on('knowledge-delete',id=>{
  const k=get(id)
  if(k.area==='People')return confirmAction('Forget this person?','Remove this contact and its saved knowledge from the Brain.','Forget',()=>action('brain.delete',rev(k)),true)
  confirmAction('Delete knowledge?','The saved text and any source used only by this item will be removed. Uploaded files remain in Artifacts.'+(k.scope==='private'?'':' It can be restored from To review for 30 days.'),'Delete',()=>action('brain.delete',rev(k)),true)
})
on('knowledge-edit',id=>{
  const k=get(id)
  const slots=key=>[['','No section'],...Object.keys(areas[key].slots),...(key==='Customers'?['Accounts']:[])]
  const html=`${stamp(k)}${field('title','Title',k.title,'maxlength="180" autofocus')}
    <div class="field-row">${select('area','Area',Object.keys(areas),k.area)}${select('slot','Section',slots(k.area),k.slot)}</div>
    ${area('text','Knowledge',k.text,'required rows="10" maxlength="250000"')}
    ${area('description','Description',k.description,'rows="3" maxlength="1200"')}
    ${k.inferred?'<p class="dialog-hint">After an edit, this item returns to To review.</p>':''}${footer('Save changes')}`
  dialog('Edit knowledge',html,{cls:'side-sheet',width:576,init:form=>{
    form.elements.area.onchange=e=>{form.elements.slot.innerHTML=choices(slots(e.target.value),'')}
  },submit:async vals=>{
    await action('brain.edit',{...rev(k),...vals})
    await fire('knowledge',id)
  }})
})
on('source',key=>readRecord(key,src=>{
  const children=all('knowledge').filter(k=>k.source===key)
  const admin=mayManage(src)
  const view=`${stamp(src)}
    <div class="line"><span class="pill">${icon(sourceIcons[src.type],14)}${h(src.type)}</span><small>${src.enabled?'Enabled':'Disabled'}</small></div>
    ${metadata(src)}
    ${origin(src)}
    ${src.url?`<p class="source-url">${h(src.url)}</p>`:''}
    ${refreshControls(src,children)}${byline(src)}
    ${src.notice?`<p class="dialog-hint">${h(src.notice)}</p>`:''}
    ${src.folder?`<p class="dialog-hint">${h(src.folder)} / ${h(src.relative||src.title)}</p>`:''}
    ${get(src.folderId)?button(icon('Folder')+'Open folder','go','brain/folder/'+src.folderId,'btn'):''}
    ${get(src.artifact)?button(icon('File')+'Open file','preview',src.artifact,'btn'):''}
    ${get(src.job)?button('Open original conversation','job',src.job,'btn'):''}
    <div class="stack"><h3>Knowledge from this source</h3>${children.map(knowledgeLine).join('')}</div>
    <details class="original"><summary>${src.transcribed?'Submitted transcription':'Original text'}</summary><pre>${h(src.original||'No readable text.')}</pre></details>
    ${admin?`<div class="flex wrap">
      ${mine(src)&&!src.room&&!src.site&&!src.folder?button('Change access','source-access',src.id,'btn'):''}
      ${button(src.enabled?'Disable':'Enable','source-enable',src.id,'btn')}
      ${mine(src)?button('Earlier versions','history',src.id,'quiet'):''}
      ${button('Remove source','source-remove',src.id,'quiet danger')}
    </div>`:''}`
  dialog(src.title,view,{form:false,cls:'side-sheet knowledge-record',width:576})
}))
on('source-enable',async key=>{
  const src=get(key)
  await action('source.toggle',{...rev(src),enabled:!src.enabled})
  await fire('source',key)
})
on('source-remove',key=>{
  const src=get(key)
  confirmAction('Remove this source?',src.site?'This removes the page and its knowledge. Future checks of this website will skip it.':'This removes its knowledge from every area. Any original file stays in Artifacts.','Remove source',()=>action('source.delete',rev(src)),true)
})
on('source-access',key=>{
  const src=get(key)
  dialog('Change access',`${audience(src)}
    <p class="dialog-hint">This changes access to the original source, linked knowledge and any uploaded file. Inferred knowledge will need another review. Previous replies and downloaded copies are unchanged.</p>
    ${footer('Change access')}`,{
    init:form=>{
      wireAudience(form)
      for(const opt of form.elements.audience.options) if(get(opt.value)) opt.disabled=true
    },submit:async vals=>{
      await action('source.access',{...rev(src),...readAudience(vals)})
      await fire('source',key)
    }})
})
