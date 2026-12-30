// Render the same versioned decision in a turn, the dock, or a schedule.
// Never substitute a newer job version when processing an older visible card.
import {s,action,get,mine,afterDraw,needsAction,who} from './state.js'
import {confirmRoomDeletion} from './room-review.js'
import {browserQuestion} from './browser-run.js'
import {signInCard} from './agent-browser.js'
import {review,editReplacement,confirmRemoval} from './change-review.js'
import {proposed,standingList} from './appcall.js'
import {mailCard,mailSend} from './mail-card.js'
import {everyCard} from './for-every.js'
import {weighedRequest} from './weigh-card.js'
import {icon} from './icons.js'
import {$,$$,on,fire,h,ib,button,menu,row,dialog,dismiss,field,area,footer,date,clock,rev,toast,announce} from './ui.js'

function verdict(j) {
  if(j.wait==='room')return 'Run once'
  // A model's own tool call is allowed or declined as it stands. The server refuses an edit.
  // The button is named by the server, from the tool and what will be sent.
  if(j.modelCall)return j.proposal?.verb||'Allow once'
  const tool=j.proposal?.tool
  if(j.toolCall)return 'Allow once'
  if(tool==='remember')return 'Submit for review'
  if(tool==='plan')return 'Start the plan'
  if(tool==='rules')return 'Add to the rules'
  if(tool==='guest')return 'Send'
  return tool==='brief'?'Save brief':'Save '+tool
}
// The server checks all of this again. This only keeps a button away that it would refuse.
const notPlain=['room','schedule','delegatedBy','handoff','parentJob','planJob','pageTarget','folderEvent','beside','handedBy','outsideWords','readOutside','toolCall','modelCall','run','roomRequest','noteRequest','noteTarget','folderTarget','revises','ruled','written','boardRun','outsideMessage','browser','batchFrom','decider','leadCard','guest','planTasks','weekReview']
function mayJustDoIt(j){
  const agent=get(j.agent)
  return j.wait==='approval' && j.scope==='private' && mine(j) && !notPlain.some(k=>j[k]) &&
    ['page','draft','file','remember','brief'].includes(j.proposal?.tool) && j.permission==='Ask me first' &&
    !!agent && mine(agent) && agent.scope==='private' && agent.permission==='Ask me first' && !agent.archived && !agent.seat
}
const identity=j=>j.id+'|'+j.version
// A rule gave the yes to somebody else. The person who asked can still say no.
const givenAway=j=>mine(j)&&!!j.decider&&j.decider.person!==s.ws.actor
function current(key){
  const [id,version]=key.split('|')
  const job=get(id)
  if(job?.status==='waiting'&&job.version===Number(version)&&(needsAction(job)||givenAway(job)))return job
  toast('This request changed. Review the latest card.',true)
}
export function requestCard(j,full=false,queue=false) {
  if(j.wait==='browser')return browserQuestion(j)
  if(j.wait==='approval'&&j.proposal?.tool==='web_sign_in')return signInCard(j)
  if(j.proposal?.tool==='email')return mailCard(j,full,queue)
  if(j.wait==='approval'&&j.proposal?.tool==='every')return everyCard(j)
  const given=givenAway(j)
  const room=j.wait==='room', c=j.proposal, can=needsAction(j)||given
  const key=identity(j)
  const label=room?'Room approval required':c?'Approval required':'Question'
  const change=review(j)
  const submit=change?.verdict || verdict(j)
  const more=can&&c&&!j.toolCall&&!change?.stale?ib('Ellipsis','More options for this request','request-menu',key,'',17,'aria-haspopup="menu"'):''
  const extra=j.toolCall?'<p>Only these arguments go to the local tool. The result stays in this chat. Check that the service and inputs are safe.</p>':room?`<p>${h(who(j.owner))} · ${h(j.agentName)} · ${h(j.model)}. This allows one run. Any proposed write still requires its own decision.</p>`:''
  const text=change?change.text:c?.text || (room?j.prompt:'')
  const laid=!change&&c?.view
  const prompt=c?`<p class="muted">${h(j.agentName)} · ${j.room?'Room':'Private'} · ${h(j.modelCall?c.name:change?.operation||'Local '+c.tool)}</p>`:''
  const until=j.askUntil?`<small>Expires ${date(j.askUntil)} · ${clock(j.askUntil)}</small>`:''
  const decline=button(queue?'Dismiss':'No','deny',key,'quiet','aria-keyshortcuts="Escape"')
  const other=change?.redirect?button('Change something','request-redirect',key,'btn'):''
  const choices=!text&&j.wait==='question'&&Array.isArray(j.options)?j.options.filter(o=>typeof o==='string'&&o.trim()):[]
  const buttons=given?decline:change?.stale||c?.secret?decline+other:decline+other+
    (c&&!j.toolCall&&(!j.modelCall||c.editable)&&!change?.locked?button('Edit','edit-request',key,'btn'):'')+
    (text?button('Show all','show-request',key,'primary','hidden')+
          (!change&&mayJustDoIt(j)?button(h(`Save, and set ${j.agentName} to Just do it`),'just-do-it',key,'btn','data-also disabled'):'')+
          (c?.chat?button('Allow in this chat','approve-chat',key,'btn','data-also disabled'):'')+
          (c?.always?button('Always for this script','approve-always',key,'btn','data-also disabled'):'')+
          (c?.stop?button('Don’t ask again for this','approve-always',key,'btn','data-also disabled'):'')+
          button(h(submit),'approve',key,'primary','disabled aria-keyshortcuts="Meta+Enter Control+Enter"')
      :choices.map(opt=>button(h(opt),'answer-choice',key,'btn',`data-choice="${h(opt)}"`)).join('')+
        button('Answer','answer',key,choices.length?'quiet':'primary'))
  return `<section class="request${full?' full-request':''}" tabindex="-1" aria-label="${label}" data-decision="${key}">
    <div class="line"><div class="flex">${icon(c||room?'Shield':'MessageCircle',18)}<strong>${h(j.question)}</strong></div>${more}</div>
    ${extra}${prompt}${change?.extra||''}
    ${laid?proposed(c.view,text):text?`<pre data-proposed tabindex="0" aria-label="${room?'Requested prompt':'Proposed contents'}" dir="auto">${h(text)}</pre>`:''}
    ${(c?.fields||[]).map(([name,value])=>`<small>${h(name)}: ${h(value)}</small>`).join('')}
    ${j.decider?`<small>${h(j.decider.why)}${given?` ${h(j.decider.name)} decides. You can still say No.`:''}</small>`:''}
    ${c?.note?`<small>${h(c.note)}</small>`:''}
    ${weighedRequest(j)}
    ${c?.secret?'<p role="status">Something here looks like a secret. It is hidden, and this request can only be declined.</p>':''}
    ${until}
    ${can?`<small data-scroll-hint hidden>Read to the end to enable ${h(submit)}.</small>
      <div class="flex end wrap" data-answers>${buttons}</div>`:
      `<small>Waiting for ${room?'the room owner':h(who(j.owner))}</small>`}
  </section>`
}

function checkSize(card) {
  const content=$('[data-proposed]',card), allow=$('[data-cmd="approve"]',card)
  if(!allow || !content || !card.isConnected)return
  const full=card.classList.contains('full-request')
  const overflow=content.scrollHeight>content.clientHeight+1
  const pending=overflow && (!full || content.scrollTop+content.clientHeight<content.scrollHeight-1)
  const more=$('[data-cmd="show-request"]',card)
  allow.hidden=!full && overflow
  more.hidden=!allow.hidden
  allow.disabled=!!card.dataset.sending || pending || !content.clientHeight
  for(const also of $$('[data-also]',card))[also.hidden,also.disabled]=[allow.hidden,allow.disabled]
  $('[data-scroll-hint]',card).hidden=!full || !pending
  content.tabIndex=overflow&&full?0:-1
  if(overflow && !full)content.scrollTop=0
  card.classList.toggle('shortened',allow.hidden)
}
const sizes=new ResizeObserver(entries=>{
  for(const {target} of entries)checkSize(target.closest('.request') || target)
})
export function observeRequests(root=document){
  if(root===document)sizes.disconnect()
  for(const card of $$('.request[data-decision]',root)){
    const box=$('[data-proposed]',card)
    if(!box)continue
    sizes.observe(box)
    box.onscroll=()=>checkSize(card)
    checkSize(card)
  }
}
afterDraw(()=>{
  if(!s.ws)return
  // Dialog content is outside the reactive shell. Close a stale review,
  // including one that lost access, instead of approving the latest revision.
  for(const card of $$('#dialog [data-decision]')){
    const [id,version]=card.dataset.decision.split('|')
    if(get(id)?.version!==Number(version)||review(get(id))?.stale){
      if(!card.dataset.sending)toast('This request changed. Reopen it to review the latest state.')
      dismiss()
      break
    }
  }
  observeRequests()
  // A revision in another thread redraws the shell. Restore only into the
  // original surface and the exact revision that was being corrected.
  const pending=s.filters.redirect
  if(!pending||pending.box.isConnected)return
  const {key,scroll,box}=pending
  const target=$$('.transcript').find(t=>t.dataset.scroll===scroll)
  const next=target && $$('.request',target).find(c=>c.dataset.decision===key)
  if(next){
    $('[data-answers]',next).hidden=true
    next.append(box)
    if(pending.focus && document.activeElement===document.body)$('input',box).focus({preventScroll:true})
  }else delete s.filters.redirect
})
on('review-scheduled',id=>{
  const j=get(id)
  if(!j?.schedule||!needsAction(j))return fire('receipt',id)
  const panel=dialog(get(j.schedule)?.name||'Scheduled run',`<p class="prewrap">${h(j.prompt)}</p>${requestCard(j)}
    ${button('Open conversation','job',id,'quiet')}`,{form:false,width:520})
  observeRequests(panel)
  $('.request',panel).focus()
})
on('show-request',key=>{
  const j=current(key)
  if(!j)return
  const panel=dialog('Review the full request',requestCard(j,true),{form:false,width:650})
  observeRequests(panel)
  $('[data-proposed]',panel).focus()
})
async function decide(choice,key,el){
  const j=current(key),card=el.closest('.request')
  if(!j||!card||card.dataset.sending)return
  if(choice!=='deny'){
    checkSize(card)
    if(el.hidden||el.disabled)return
    if(j.roomRequest?.operation==='delete')return confirmRoomDeletion(j,key)
    if(j.proposal?.tool==='forget')return confirmRemoval(j,key)
  }
  const container=card.closest('dialog')
  card.dataset.sending='true'
  el.disabled=true
  try{
    const mail=choice==='approve'&&mailSend(j)
    await (mail?action('mail.send',mail):action('job.respond',{...rev(j),choice}))
    if(container && card.isConnected)dismiss()
    if(choice!=='deny')document.dispatchEvent(new CustomEvent('sent'))
    else announce('Declined')
  }finally{
    delete card.dataset.sending
    el.disabled=false
    checkSize(card)
  }
}
on('approve',(key,el)=>decide('approve',key,el))
on('just-do-it',(key,el)=>decide('just_do_it',key,el))
on('approve-chat',(key,el)=>decide('chat',key,el))
on('approve-always',(key,el)=>decide('always',key,el))
on('deny',(key,el)=>decide('deny',key,el))
on('edit-request',key=>{
  const j=current(key)
  if(!j)return
  if(review(j))return editReplacement(j,key)
  if(j.wait==='draft')return fire('mail-edit',key)
  const title=j.modelCall&&j.proposal?.editable?j.proposal.title??'':j.proposal.name
  const body=j.modelCall&&j.proposal?.editable?j.proposal.body??'':j.proposal.text
  const needBody=j.proposal?.tool==='add_task'?'':' required'
  dialog('Edit proposal',field('name','Title',title,'required maxlength="180"')+
    area('text','Contents',body,`rows="8"${needBody} maxlength="50000"`)+footer('Save edits'),
    {submit:values=>action('job.respond',{...rev(j),choice:'edit',...values})})
})
on('answer',key=>{
  const j=current(key)
  if(!j)return
  dialog('Answer '+j.agentName,area('text',j.question,'','autofocus required rows="5" maxlength="50000"')+
    footer('Continue'),{submit:values=>action('job.respond',{...rev(j),choice:'answer',...values})})
})
on('answer-choice',async(key,el)=>{
  const j=current(key),card=el.closest('.request')
  const text=(el.dataset.choice||'').trim()
  if(!j||!card||!text||card.dataset.sending)return
  const container=card.closest('dialog')
  card.dataset.sending='true'
  el.disabled=true
  try{
    await action('job.respond',{...rev(j),choice:'answer',text})
    if(container && card.isConnected)dismiss()
    document.dispatchEvent(new CustomEvent('sent'))
  }finally{
    delete card.dataset.sending
    el.disabled=false
  }
})

on('request-menu',(key,el)=>{
  const j=current(key)
  if(!j)return
  const primary=j.wait==='draft'?row('Pencil','Replace draft','mail-replace',key):
    row('Pencil','Tell the agent what to do instead','request-redirect',key)
  const popup=menu(el,primary+
    row('Shield','What’s allowed in this chat','request-permission',key),
    {label:'Request options',align:'end',width:300})
  for(const btn of $$('button',popup))btn.origin=el.closest('.request')
})
on('request-permission',key=>{
  const j=current(key)
  if(!j)return
  dialog('What’s allowed in this chat',`<p>${h(j.agentName)} · ${h(j.permission)} · ${h(j.location)}</p>
    ${standingList(j.agent,j.thread)}
    <small>Current agent tools</small><p>${h(get(j.agent)?.tools.map(t=>t==='Computer'?'Change files on this Mac':t==='Mac'?'Use other apps on this Mac':t).join(', ')||'None')}</p>
    ${button('Manage automatic saves','go','settings/privacy','btn')}`,{form:false})
})
on('request-redirect',(key,el)=>{
  const j=current(key),card=el.origin || el.closest('.request')
  if(!j || !card?.isConnected)return
  const buttons=$('[data-answers]',card)
  buttons.hidden=true
  const box=document.createElement('div')
  box.className='stack new-request'
  box.innerHTML=field('instead','What should '+j.agentName+' do instead?','','required maxlength="32000"')+
    `<small>This replaces the proposal with a new request.${j.schedule?' The schedule stays the same.':''}</small>
    <div class="flex end">${button('Cancel','cancel-redirect',key,'quiet')}${button('Send','send-redirect',key,'primary','disabled')}</div>`
  card.append(box)
  const input=$('input',box)
  const scroll=card.closest('.transcript')?.dataset.scroll
  if(scroll) {
    const pending=s.filters.redirect={box,scroll,key}
    input.onfocus=()=>pending.focus=true
    input.onblur=()=>{if(box.isConnected)pending.focus=false}
  }
  input.oninput=()=>$('[data-cmd="send-redirect"]',box).disabled=!input.value.trim()
  input.focus()
})
on('cancel-redirect',(_,el)=>{
  const card=el.closest('.request')
  if(s.filters.redirect?.box===$('.new-request',card))delete s.filters.redirect
  $('.new-request',card).remove()
  $('[data-answers]',card).hidden=false
  $('[data-cmd="request-menu"]',card)?.focus()
})
on('send-redirect',async (key,el)=>{
  const j=current(key),card=el.closest('.request')
  if(!j||card.dataset.sending)return
  const text=$('input',card).value.trim()
  if(!text)return
  card.dataset.sending='true'
  el.disabled=true
  try{
    const old=await action('job.redirect',{...rev(j),text})
    if(s.ws?.id===old.workspace && get(old.replacedBy))await fire('job',old.replacedBy)
  }finally{
    delete card.dataset.sending
    el.disabled=false
  }
})

document.addEventListener('keydown',e=>{
  if(e.defaultPrevented||e.repeat||e.isComposing||$('#popover'))return
  const card=e.target.closest('.request[data-decision]')
  if(!card)return
  const redirect=$('.new-request',card)
  let target
  // In the notch, Escape closes the notch and leaves the request waiting.
  if(e.key==='Escape')target=redirect?'cancel-redirect':card.closest('.notch')?'':'deny'
  if(e.key==='Enter'&&redirect&&e.target.matches('input'))target='send-redirect'
  if(e.key==='Enter'&&!redirect&&(e.ctrlKey||e.metaKey)){
    target=$('[data-cmd="show-request"]:not([hidden])',card)?'show-request':'approve'
  }
  if(!target)return
  const el=$('[data-cmd="'+target+'"]',card)
  if(!el)return
  e.preventDefault()
  e.stopImmediatePropagation()
  if(!el.disabled)el.click()
},true)
