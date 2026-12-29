// What can be done with an entry of Needs you besides deciding it, and the entries Mercury works
// out itself: failed runs, schedules that stopped and work that is stuck.
import {s,action,get,agents,lead,active} from './state.js'
import {$,on,fire,h,button,ib,menu,row,dialog,select,area,footer,rev,announce,confirmAction} from './ui.js'
import {icon} from './icons.js'
import {incomingRows} from './inbox.js'

const zone=()=>s.ws.personal.zone==='Automatic'?Intl.DateTimeFormat().resolvedOptions().timeZone:s.ws.personal.zone
/** Entries that are closed here. A request is only closed on its own card. */
const closable=item=>['notice','roomTask','noteCheck'].includes(item.kind)
export const pinned=id=>!!s.ws.inbox.marks?.pinned.includes(id)
export const urgent=item=>pinned(item.id)||!(item.kind==='todo'&&item.type==='todo'||
  ['roomTask','noteCheck','stillTrue','workflowProposal','received'].includes(item.kind))

export function advice(item){
  if(item.kind==='notice')return {failed:'Retry the run, or open it to see what failed.',
    stuck:'Open the run, then stop it or leave it working.',stopped:'Fix what stopped it, then resume the schedule.'}[item.about]
  if(item.kind==='todo')return item.type==='todo'?'Do it, or move it to another day.':'Keep the promise, or say where it stands.'
  if(item.kind==='roomTask')return 'Update the task.'
  if(item.kind==='boardCard')return 'Decide about the card.'
  if(item.kind==='noteCheck')return 'Check which value is right.'
  if(item.kind==='decision')return 'Say yes or no for a colleague.'
  if(item.kind==='stillTrue')return item.about==='disagree'?'Say which one is right.':'Say whether it still holds.'
  if(item.kind==='workflowProposal')return 'Decide on the workflow.'
  if(item.kind==='received')return 'Read it, then keep or dismiss it.'
  if(item.kind==='incoming')return 'Answer it, or put it aside.'
  return {approval:'Check it and answer.',question:'Answer the question.',draft:'Review the draft.',
    room:'Allow or refuse one run.'}[item.wait]||'Open it.'
}

export const noticeTicket=item=>button(`${icon(item.about==='stopped'?'Repeat':'Clock3',20)}<span class="fill">
  <strong class="clip">${h(item.title)}</strong><span class="clip">${h(item.detail)}</span></span>`+icon('ChevronRight',14),
  'needs-open',item.id,'ticket')

export const moreButton=item=>item.kind==='todo'||item.kind==='decision'||item.wait==='draft'?'':
  ib('Ellipsis','Options for this entry','needs-menu',item.id,'',15,'aria-haspopup="menu"')

/** Refusing a request from its menu. A run in the browser is ended with Stop instead. */
export const refuseRow=item=>item.kind==='job'&&item.wait!=='browser'?row('CircleX','Say no…','needs-refuse',item.id):''
/** The rows every entry can offer: put it off and pin it. */
export const laterRows=item=>row('Clock3','Tomorrow','needs-mark',item.id+'|tomorrow')+
  row('CalendarDays','Next week','needs-mark',item.id+'|week')+
  row('Pin',pinned(item.id)?'Unpin':'Pin to the top','needs-mark',item.id+'|'+(pinned(item.id)?'unpin':'pin'))

on('needs-open',id=>{
  const item=get(id)
  if(!item)return
  if(item.kind==='notice')return item.about==='stopped'?fire('schedule',item.schedule):fire('job',item.job)
  if(item.kind==='incoming')return fire('incoming-open',id)
  const where={boardCard:['board',item.room],todo:['task-chat',id],roomTask:['room-task',id],noteCheck:['knowledge',item.note],
    decision:['decision',id],stillTrue:['still-true',id],workflowProposal:['flow-plan',id],received:['received',id]}[item.kind]||['job',id]
  return fire(...where)
})
on('needs-menu',(id,el)=>{
  const item=get(id)
  if(!item)return
  const notice=item.kind==='notice'
  menu(el,(notice&&item.about==='failed'?row('RefreshCw','Retry the run','retry-scheduled',item.job):'')+
    (notice&&item.about==='stuck'?row('Square','Stop the run','stop',item.job):'')+
    (closable(item)?row('Check','Done','needs-mark',id+'|done')+row('X','Dismiss','needs-mark',id+'|dismiss')+
      row('Bot','Hand to an agent…','needs-hand',id):'')+
    (item.kind==='incoming'?incomingRows(item):'')+
    refuseRow(item)+laterRows(item)+row('MessageCircle','Open where it came from','needs-open',id),
    {align:'end',label:'Entry options',width:256})
})

on('needs-refuse',id=>{
  const item=get(id)
  if(!item)return
  const version=item.version
  confirmAction('Say no to this request?',(item.question||item.prompt)+' Nothing is done. This cannot be undone.','Say no',
    ()=>action('job.respond',{id,version,choice:'deny'}))
})

const undos=new Map()
let count=0
/** Says what happened, with a way back for a few seconds. */
export function undoable(text,undo){
  const key=String(++count)
  undos.set(key,undo)
  const item=document.createElement('div')
  item.className='toast flex'
  item.innerHTML=h(text)+' '+button('Undo','needs-undo',key,'link')
  $('#alerts').append(item)
  setTimeout(()=>{item.remove();undos.delete(key)},8000)
}
on('needs-undo',async(key,el)=>{
  const undo=undos.get(key)
  undos.delete(key)
  el.closest('.toast').remove()
  if(!undo)return
  await undo()
  announce('Undone')
})

const said={done:'Done',dismiss:'Dismissed',tomorrow:'Back tomorrow at 9',week:'Back in a week at 9',
  pin:'Pinned to the top',unpin:'Unpinned'}
const set=(id,choice)=>action('attention.set',{id,choice,zone:zone()})
on('needs-mark',async key=>{
  const [id,choice]=key.split('|'),wid=s.ws.id
  await set(id,choice)
  if(s.ws?.id!==wid)return
  undoable(said[choice],()=>set(id,{pin:'unpin',unpin:'pin'}[choice]||'restore'))
})
on('needs-restore',id=>set(id,'restore'))
on('needs-hand',id=>{
  const item=get(id)
  if(!item)return
  const nonce=crypto.randomUUID()
  dialog('Hand to an agent',`<p><strong>${h(item.title||item.field)}</strong></p>
    ${select('agent','Agent',agents().map(a=>[a.id,a.name]),lead().id)}
    ${area('note','What should it do?','','required rows="4" maxlength="8000" autofocus')}
    <p class="dialog-hint">The agent gets this entry and your note in its own chat. It asks as usual before it changes anything.</p>
    ${footer('Hand over')}`,{submit:async values=>{
      const job=await action('attention.hand',{id,...values},{nonce})
      undoable('Handed to '+get(values.agent).name,async()=>{
        const run=get(job.id)
        if(run&&active(run))await action('job.stop',rev(run))
        await set(id,'restore')
      })
    }})
})

/** What was put off, finished or dismissed here, to bring back. */
export function putAside(){
  return (s.ws.inbox.marks?.hidden||[]).map(mark=>{
    const item=get(mark.id)
    if(!item)return ''
    const state=mark.state==='later'?'Put off':mark.state==='done'?'Done':'Dismissed'
    return `<div class="line"><div class="fill"><strong class="clip">${h(item.title||item.question||item.field||item.agentName)}</strong>
      <small>${state}</small></div>${button('Restore','needs-restore',mark.id,'quiet')}</div>`
  }).join('')
}
document.addEventListener('toggle',event=>{
  if(event.target.matches?.('[data-later]'))s.filters.later=event.target.open
},true)
