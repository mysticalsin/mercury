import {decisionTicket} from './who-decides.js'
import {roomTaskTicket} from './room-tasks.js'
import {taskTicket,hiddenTasks,canClear} from './todos.js'
import {movable} from './priority.js'
import {noteTicket} from './note-checks.js'
import {stillTicket} from './staying-true.js'
import {receivedTicket} from './received.js'
import {noticeTicket,moreButton,laterRows,refuseRow,advice,urgent,putAside,undoable} from './needs.js'
import {s,waiting,get,runs,afterDraw,action,refresh,active,deferred} from './state.js'
import {$,on,h,button,ib,row,empty,menu,dialog,clock,segment,toast,announce} from './ui.js'
import {face,icon} from './icons.js'
import {incomingTicket,staleLine,checkApps} from './inbox.js'
import {inLine} from '../place.ts'

export function ticket(j,stamp) {
  if(j.kind==='notice')return noticeTicket(j)
  if(j.kind==='incoming')return incomingTicket(j)
  if(j.kind==='roomTask')return roomTaskTicket(j)
  if(j.kind==='todo')return taskTicket(j)
  if(j.kind==='boardCard')return button(icon('ClipboardCheck',20)+`<span class="fill"><strong class="clip">${h(j.title)}</strong>
    <span class="clip">${h(get(j.room)?.name)} · ${h(j.decide?j.why:j.reason)}</span></span>`+icon('ChevronRight',14),'board',j.room,'ticket')
  if(j.kind==='noteCheck')return noteTicket(j)
  if(j.kind==='stillTrue')return stillTicket(j)
  if(j.kind==='decision')return decisionTicket(j,face(get(j.agent),24),icon('ChevronRight',14))
  if(j.kind==='received')return receivedTicket(j)
  if(j.kind==='workflowProposal')return button(face(get(j.lead),24)+`<span class="fill"><strong>${h(get(j.room)?.name)} · Workflows</strong>
    <span class="clip">${h(j.intent)} · ${h(j.spec.name)}</span></span>`+icon('ChevronRight',14),'flow-plan',j.id,'ticket')
  if(j.wait==='draft'){
    return `<div class="ticket draft-ticket">${face(get(j.agent),24)}
      <div class="fill"><strong class="clip">${h(j.proposal.name)}</strong><span class="clip">${h(j.agentName)} · ${h(j.proposal.to.join(', '))}</span></div>
      ${button('Review','review-draft',j.id,'btn')}
      ${ib('Ellipsis','Draft options','draft-options',j.id,'',15,'aria-haspopup="menu"')}</div>`
  }
  const review=!!j.schedule&&j.status==='waiting'
  const state={queued:inLine(),running:'Working'}[j.status]||(j.wait==='sleep'?'Sleeping':j.wait||j.status)
  return button(`${face(get(j.agent),24)}<span class="fill"><strong class="clip">${h(j.agentName)} · ${h(state)}</strong><span class="clip">${h(j.question&&j.status==='waiting'?j.question:j.prompt)}</span></span>
     <small>${review?'Review':clock(stamp??j.updated)}</small>${icon('ChevronRight',14)}`,review?'review-scheduled':active(j)?'job':'receipt',j.id,'ticket')
}
on('draft-options',(id,el)=>{
  const item=get(id)
  if(!item||item.wait!=='draft')return
  menu(el,row('Clock3','Not now','draft-later',id+'|'+item.version)+refuseRow(item)+laterRows(item)+row('MessageCircle','Open chat','job',id),
    {align:'end',label:'Draft options'})
})
on('draft-later',async key=>{
  const [id,version]=key.split('|'),wid=s.ws.id
  await action('mail.defer',{id,version:Number(version)})
  if(s.ws?.id!==wid)return
  if($('#dialog[open] .attention-list'))show('later')
  else $('[data-cmd="show-later"]')?.focus()
  announce('Draft set aside. Not sent.')
  const after=get(id)
  if(after)undoable('Draft set aside',()=>action('mail.restore',{id,version:after.version}))
})
on('show-later',()=>show('later'))
const deferredList=()=>runs().filter(deferred).sort((a,b)=>b.ended-a.ended)
export function attention(title){
  const list=waiting()
  const hidden=deferredList().length
  const aside=(s.ws.inbox.marks?.hidden||[]).length
  const entry=([j,i])=>movable(j,ticket(j)+moreButton(j),i,list.length)
  const ranked=list.map((j,i)=>[j,i])
  const now=ranked.slice(1).filter(([j])=>urgent(j)), later=ranked.slice(1).filter(([j])=>!urgent(j))
  const extras=`<div class="flex attention-controls">
    ${hidden?button('Show '+hidden+' deferred','show-later','','quiet'):''}
    ${aside?button(aside+' put aside','show-later','','quiet'):''}
    ${list.length?`<small>${list.length}</small>`:''}
    ${list.length>4?button('All','attention-list','all','quiet all-needs'):''}
    ${ib('Ellipsis','Needs you options','attention-menu','','needs-menu',16,'aria-haspopup="menu"')}
  </div>`
  return title('Needs you',extras)+staleLine()+(list.length?
    `<div class="tickets attention-tickets" data-scroll="tickets-Needs you">
      <div class="needs-first"><small>First: ${h(advice(list[0]))}</small>${entry(ranked[0])}</div>
      ${now.map(entry).join('')}
      ${later.length?`<details class="needs-later" data-later ${s.filters.later?'open':''}><summary>Later · ${later.length}</summary>${later.map(entry).join('')}</details>`:''}
    </div>`:
    hidden?empty('Mail','Drafts set aside','Restore a draft here or in Drafts to review it again.'):
      empty('Inbox','Nothing needs you yet','When an agent wants a yes from you, it lands here first.'))
}
on('attention-menu',(_,el)=>menu(el,
  row('RefreshCw','Check now','check-attention')+
  row('Plus','Add a to-do','add-task')+
  row('Mail','Look in connected apps…','inbox-setup')+
  (canClear()?row('ListChecks','Clear all','clear-tasks'):'')+
  row('Inbox','All','attention-list','all')+
  row('ArrowDown','Change order','attention-list','reorder')+
  row('ListFilter','How it ranks','attention-rank')+
  '<hr><small>Review each decision or draft on its own card. None can be cleared in bulk.</small>',
  {label:'Needs you options',align:'end',width:255}))
on('check-attention',async()=>{
  await refresh(true)
  toast(await checkApps()?'Looking in your connected apps.':'Updated from this workspace.')
  $('[data-cmd="attention-menu"]')?.focus()
})
on('attention-rank',()=>dialog('How it ranks',`
  <p>Recent direct requests come first. Scheduled and older items follow. Drag a row or use Alt and the arrow keys to rearrange the list for a day. Moving a request up or down also adjusts its agent’s priority within each group. Newer items break ties.</p>
  ${button('Change order','attention-list','reorder','btn')}
  <p>Approvals stay until you decide or the request closes. Choosing Not now on a draft closes it unsent in all windows. Restore it to return it to review.</p>
  <small>To-dos and past-due promises appear here too. Snoozed items return at 9 am. Clear all dismisses active to-dos only. Messages in your other apps show here only for accounts you switch on.</small>
  ${button('Filtered, snoozed and handled'+icon('ChevronRight',15),'attention-list','later','btn')}`,{form:false}))

const views=[['all','All'],['by-agent','By agent'],['later','Deferred'],['handled','Handled'],['reorder','Order']]
function body(mode){
  const pending=waiting()
  const list=mode==='later'?[...deferredList(),...hiddenTasks()]:
    mode==='handled'?runs().filter(j=>!active(j)&&!deferred(j)).sort((a,b)=>b.ended-a.ended).slice(0,60):pending
  if(mode==='reorder')return orderView(list)
  const marked=mode==='later'?putAside():''
  if(!list.length&&!marked)return `<p class="dialog-hint">${mode==='later'?'No drafts set aside.':mode==='handled'?'Nothing handled yet.':'Nothing needs you yet.'}</p>`
  if(mode==='by-agent'){
    const groups=new Map()
    for(const item of list){
      const id=item.agent||item.lead
      if(!groups.has(id))groups.set(id,[])
      groups.get(id).push(item)
    }
    return [...groups].map(([id,jobs])=>`<section class="stack">
      <h3 class="flex">${face(get(id),22)}${h(get(id)?.name||'Workspace')}<small>${jobs.length}</small></h3>
      ${jobs.map(j=>ticket(j)).join('')}</section>`).join('')
  }
  if(mode==='later')return marked+list.map(j=>j.kind==='todo'?taskTicket(j,true):`<div class="line">
    <div class="fill">${button(face(get(j.agent),20)+h(j.proposal.name),'job',j.id,'ticket')}<small>${h(j.agentName)} · Not sent</small></div>${button('Restore','restore-decision',j.id+'|'+j.version,'quiet')}</div>`).join('')
  return (mode==='handled'?'<small>Most recent runs · up to 60</small>':'')+
    list.map(j=>mode==='all'?`<div class="ranked-row">${ticket(j)}${moreButton(j)}</div>`:ticket(j)).join('')
}
function orderView(list){
  const inbox=s.ws.inbox
  return `<p class="dialog-hint">Drag a row or press Alt and an arrow key. Your order holds for one day. Agent preferences last until you reset them.</p>
    ${list.map((j,i)=>movable(j,ticket(j),i,list.length,true)).join('')||'<small>Nothing needs you yet.</small>'}
    ${inbox.expires||inbox.learned?button('Reset order and preferences','attention-reset','','quiet'):''}`
}
function show(mode='all'){
  const box=dialog('Needs you',`${segment(views,mode,'attention-mode','Show')}
    <div class="stack attention-list" data-inbox="${mode}">${body(mode)}</div>`,
    {form:false,width:600,cls:'attention-dialog'})
  $('[data-key="'+mode+'"]',box).focus({preventScroll:true})
}
on('attention-list',show)
on('attention-mode',show)
on('restore-decision',async key=>{
  const [id,version]=key.split('|'),wid=s.ws.id
  await action('mail.restore',{id,version:Number(version)})
  if(s.ws?.id!==wid)return
  announce('Draft restored to Needs you')
  if(!$('#dialog[open]')){
    const btn=$('[data-cmd="review-draft"][data-key="'+id+'"]')||$('[data-job="'+id+'"]')
    btn?.focus({preventScroll:true})
  }
})
afterDraw(()=>{
  const list=$('#dialog[open] [data-inbox]')
  if(!list)return
  const html=body(list.dataset.inbox)
  const previous=$('[data-cmd]:focus',list)
  const scroll=list.scrollTop
  if(html===list.rendered)return
  list.innerHTML=html
  list.rendered=html
  list.scrollTop=scroll
  if(previous){
    const next=$('[data-cmd="'+previous.dataset.cmd+'"][data-key="'+CSS.escape(previous.dataset.key)+'"]',list)
    const target=next||$('button',list)||$('#dialog [aria-pressed=true]')
    target?.focus({preventScroll:true})
  }
})
