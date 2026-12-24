import {s,lead,get,runs,waiting,draw,preference,needsAction,action,mine,afterDraw} from './state.js'
import {icon,face,mark} from './icons.js'
import {$,on,fire,guard,h,ib,button,disabled,announce} from './ui.js'
import {block,setting,open,toggle,range,choicesPref,change,muted} from './settings-ui.js'
import {describeKey,matchesNotch} from './shortcuts.js'
import {paused,quietNow,shouldNotify,dropInWindow} from './notifications.js'
import {hasNotch,outside,floats} from './native-host.js'
import {requestCard} from './decisions.js'
import {waitingToGo} from './computer.js'
import {displayChoice} from './screens.js'
import {testCard} from '../native.ts'
import {paced} from './pace.js'
import {offered,inLine} from '../place.ts'
import {hintCard,lookForHint} from './call.js'

function illustration(p){
  const screens=['A Mac with a notch','A Mac without one'].map((text,i)=>`<div>
    <div class="screen" aria-hidden="true">
      <div class="line"><span>Mercury</span>9:41 AM</div><span class="capsule"><i></i><i>2</i></span>
    </div><small>${text}</small>
  </div>`)
  return `<div class="notch-previews" style="--width:${p.notchWidth/100};--height:${p.notchHeight/100}">${screens.join('')}</div>`
}
export function notchSettings(){
  const p=s.ws.personal
  const hotkey=p.notchShortcut?(p.notchKey==='Alt+Space'?'Option-Space':describeKey(p.notchKey)):''
  const settings=block('',illustration(p)+
    setting('Width','',range('notchWidth','Width',80,130,5))+setting('Height','',range('notchHeight','Height',100,125,5))+
    `<div class="flex end">${open('Reset','reset-notch')}</div>`,'','','notch-size')+
    block('Behaviour',setting('Live in the notch','Show work in progress. Questions and approval requests still appear when this is off.',toggle('live','Live in the notch'))+
      setting('Show answers as cards','Include recent local results in the activity list.',toggle('cards','Show answers as cards'))+
      setting('At rest','Choose what to show when nothing is running.'+(outside?'':' Here the notch stays at the top of this window.'),choicesPref('rest','At rest',['Logo','Mercury']))+
      setting('On displays without a notch',`Keep the capsule visible at rest. Off, it appears only when there is activity${hotkey?' or you press '+hotkey+(outside?'':' in this window'):''}.`,toggle('showIdle','On displays without a notch'))+
      (outside?'':setting('Haptic feedback','Needs the Mac app and a trackpad.',muted('Unavailable'))))+
    (outside?block('Where',setting('Position','Above other apps, or inside the Mercury window.',choicesPref('notchPlace','Notch position',[['Screen','Top of the screen'],['Window','In the window']]))+
      (p.notchPlace==='Window'?'':setting('Display','If a chosen display is unplugged, the notch moves to the display with the Mercury window.',
        displayChoice('notchDisplay','Notch display',[['','The one with the camera'],['window','With the Mercury window']]))+
        setting('A capsule on every display','One on each other display too.',toggle('notchEvery','A capsule on every display')))):'')+
    block('Cards',setting('Cards in the notch','Open an activity card while this window is in the background.',
      `<div class="flex">${open('Send a test','notch-preview')}${toggle('dropCards','Cards in the notch')}</div>`),'while Mercury isn’t in front')+
    block('Screen sharing',setting('Hide details',outside?'Mercury hides details by itself while your display is mirrored. macOS does not tell apps when a meeting app or a recorder captures the screen, so turn this on before you share that way.':
      'Hide the count, names and content in the notch before you share your screen. Mercury can’t detect screen sharing by itself.',toggle('discreet','Hide details')))
  return block('',setting('Show the notch',`${outside&&p.notchPlace!=='Window'?'At the top of your screen, above other apps':'Within this window'}. Hover${hotkey?' or press '+hotkey:''} to see activity. With the notch off, requests still appear in chat and on Canvas.`,toggle('notch','Show the notch')))+
    `<fieldset class="notch-adjust" aria-label="Notch options" ${disabled(!p.notch)}>${settings}</fieldset>`
}
on('reset-notch',()=>change('personal',{notchWidth:100,notchHeight:100}))
document.addEventListener('input',event=>{
  const key=event.target.dataset.preference
  if(key==='personal|notchWidth'||key==='personal|notchHeight')
    $('.notch-previews')?.style.setProperty(key.endsWith('Width')?'--width':'--height',event.target.value/100)
})

/** This window draws the notch: it is the notch window, or the notch is kept inside the workspace. */
const here=()=>hasNotch||(outside&&!floats&&s.ws?.personal.notchPlace==='Window')
// Only the window that draws the notch looks for one, so that there is one at a time.
afterDraw(()=>{if(here()&&s.ws?.personal.notch&&offered('notch'))lookForHint()})
let hover, temporary=null, hideAt, returnFocus, showDismissed=false, expiry
function clearCard(){
  clearTimeout(hideAt)
  temporary=null
}
window.addEventListener('workspace-changing',()=>{
  clearCard()
  clearTimeout(expiry)
  clearTimeout(hover)
  showDismissed=false
  returnFocus=null
})
function showCard(job){
  clearCard()
  temporary=job
  hideAt=setTimeout(()=>{clearCard();if(s.ws?.personal.notch)draw()},7200)
}
on('notch-preview',()=>{
  // Another window draws the notch.
  if(!here())return testCard()
  showCard('preview')
  s.notch=false
  draw()
})
on('notch-hide',()=>{clearCard();draw()})
on('notch-review',async id=>{
  const item=get(id)
  clearCard()
  s.notch=false
  draw()
  if(id==='preview')return fire('go','canvas')
  if(get(item?.roomLink))return fire('agent',item.roomLink)
  if(item?.kind==='notice'||item?.kind==='incoming')return fire('needs-open',id)
  if(item?.kind==='roomTask')return fire('room-task',id)
  if(item?.kind==='boardCard')return fire('board',item.room)
  if(item?.kind==='todo')return fire('task-chat',id)
  if(item?.kind==='noteCheck')return fire('note-check',id)
  if(item?.kind==='stillTrue')return fire('still-true',id)
  if(item?.kind==='decision')return fire('decision',id)
  if(item?.kind==='received')return fire('received',id)
  if(item)return fire(item.kind==='workflowProposal'?'flow-plan':'job',id)
})
function dismissible(job){
  return job.kind==='job'&&needsAction(job)&&['approval','room','draft'].includes(job.wait)
}
function describeActivity(j){
  if(j.status==='failed')return j.result.slice(0,100)
  // What was last done on this Mac, ticked only where the window showed it.
  const mac=j.ended&&j.steps.findLast(step=>step.tool==='Mac')
  if(mac)return mac.text.slice(0,100)
  if(j.wait==='approval'||j.wait==='draft'){
    const body=j.proposal?.text?.trim()
    return [j.question||'Review request',body?.slice(0,64)].filter(Boolean).join(' · ')
  }
  const state=j.wait==='room'?'Run once?':j.wait==='question'?'Question':j.wait||
    ({queued:inLine(),running:'Working'})[j.status]||j.status
  return state+' · '+j.prompt.slice(0,56)
}
function card(job,automatic=false,restore=false){
  const preview=job==='preview',plan=job?.kind==='workflowProposal'
  const a=preview?lead():get(job.lead||job.agent||job.maker)
  const notice=job?.kind==='notice'||job?.kind==='incoming'
  const title=notice?'Needs you':job?.kind==='roomTask'?'Room task · '+job.state:job?.kind==='todo'||job?.kind==='boardCard'?'Needs you':job?.kind==='noteCheck'?'Out-of-date note':job?.kind==='stillTrue'?'Still true?':preview?'Test notification':plan?'Review workflow':job.agentName
  const body=['todo','roomTask','notice','incoming','boardCard','stillTrue'].includes(job?.kind)?job.title:job?.kind==='noteCheck'?job.field:preview?'Review opens Canvas. No task has been created.':plan?job.spec.name:job.kind==='decision'?job.question:describeActivity(job)
  const label=preview||needsAction(job)?'Review':get(job.roomLink)?'Open room':'Open'
  const option=dismissible(job)?
    button(restore?'Restore':'Dismiss',restore?'notch-restore':'notch-dismiss',job.id+'|'+job.version,'quiet',
      'title="'+(restore?'Show on the notch again':'Hide from the notch and leave in Needs you')+'"'):
    automatic?ib('X','Dismiss card','notch-hide'):job.ended?ib('X','Dismiss update','dismiss-update',job.id):''
  return `<div class="notch-row">${face(a,24)}<div class="fill"><strong>${h(title)}</strong><small>${h(body)}</small></div>
    ${button(label,'notch-review',preview?'preview':job.id,'btn')}
    ${option}</div>`
}
/** The cards that can be answered right here. The others open their chat. */
const answerable=j=>j.kind==='job'&&j.status==='waiting'&&['approval','room'].includes(j.wait)&&needsAction(j)&&
  j.roomRequest?.operation!=='delete'&&j.proposal?.tool!=='forget'
function entry(job){
  if(!answerable(job))return card(job)+(job.kind==='job'?waitingToGo(job):'')
  return `<div class="notch-row">${face(get(job.agent),24)}<strong class="fill">${h(job.agentName)}</strong>
    ${button('Open chat','notch-review',job.id,'quiet')}
    ${dismissible(job)?button('Dismiss','notch-dismiss',job.id+'|'+job.version,'quiet','title="Hide from the notch and leave in Needs you"'):''}</div>
    ${requestCard(job).replace(' aria-keyshortcuts="Escape"','')}`
}
// Only a yes or a no is given here. Everything else that a card offers needs the room of the chat.
document.addEventListener('click',event=>{
  const el=event.target.closest?.('.notch .request [data-cmd]')
  if(!el||['approve','approve-chat','approve-always','deny'].includes(el.dataset.cmd))return
  event.preventDefault()
  event.stopPropagation()
  guard(fire)('notch-review',el.closest('[data-decision]').dataset.decision.split('|')[0])
},true)
on('notch-dismissed',()=>{
  showDismissed=!showDismissed
  draw()
})
for(const op of ['dismiss','restore'])on('notch-'+op,async key=>{
  const [id,v]=key.split('|'), wid=s.ws.id, opened=s.notch
  await action('notch.'+op,{id,version:Number(v)})
  if(wid!==s.ws?.id)return
  announce(op==='dismiss'?'Hidden from the notch. Still waiting in Needs you.':'Restored to the notch.')
  if(opened&&s.notch){
    const next=op==='restore'?$('.notch-row [data-cmd=notch-review][data-key="'+id+'"]'):$('[data-cmd=notch-dismissed]')
    ;(next||$('.notch-trigger'))?.focus()
  }
})

function dismissedList(removed){
  if(!removed.length)return ''
  const items=showDismissed?`<div class="notch-removed">
    <p>These still need you on Canvas.</p>${removed.map(j=>card(j,false,true)).join('')}</div>`:''
  return button(icon(showDismissed?'ChevronDown':'ChevronRight',14)+'Dismissed · '+removed.length,
    'notch-dismissed','','quiet',`aria-expanded="${showDismissed}"`)+items
}

// The short, collapsed completion and the longer, expanded review list have
// separate lifetimes. Compute both on load so restarting never replays a result.
const duration=(job,line=false)=>job.status==='failed'?(line?10000:60000):(line?3000:12000)
const counted=(n,word)=>n+' '+word+(n===1?'':'s')
/** One face for each agent at work, three at most. */
const atWork=work=>[...new Set(work.map(j=>j.agent))]
// An agent's own tool call is recorded as a step of the kind "Tool", with its name as the words.
const used=step=>step.tool==='Tool'?step.text:step.tool
const running=seconds=>String(Math.floor(seconds/60)).padStart(2,'0')+':'+String(seconds%60).padStart(2,'0')
function restingLabel(pending,work,recent){
  const tape=s.recording
  if(tape)return `<span class="notch-line"><i class="rec-dot" aria-hidden="true"></i>${tape.paused?'Paused ':''}${running(tape.seconds)}</span>`
  if(pending.length)return `<span class="notch-line">${pending.length} waiting</span>`
  if(work.length){
    const agents=atWork(work),steps=work.flatMap(j=>j.steps.filter(step=>step.tool))
    if(agents.length>1)return `<span class="clip notch-line">${agents.length} agents · ${counted(steps.length,'step')}</span>`
    if(steps.length)return `<span class="clip notch-line">${h(paced(work[0].id,`${used(steps.at(-1))} · ${counted(steps.length,'step')}`,draw))}</span>`
    else return '<span class="clip notch-line">'+(work.every(j=>j.status==='queued')?inLine():'Working')+'</span>'
  }else if(recent){
    const message=recent.status==='failed'?recent.result:recent.status
    return `<span class="clip notch-line">${h(recent.agentName)} · ${h(message.slice(0,100))}</span>`
  }
  return icon('Ellipsis',18)
}
export function notch(){
  clearTimeout(expiry)
  const p=s.ws.personal
  if(!p.notch||!here()||!offered('notch')){clearCard();return ''}
  const removed=[], pending=[]
  const hiddenIDs=new Set(s.ws.notch.dismissed)
  for(const item of waiting())(hiddenIDs.has(item.id)?removed:pending).push(item)
  if(!removed.length||!s.notch)showDismissed=false
  const stamp=Date.now(), jobs=runs()
  const recent=p.cards?jobs.filter(j=>j.decision!=='deferred' && j.ended>stamp-duration(j)
    && !s.ws.member.dismissed.includes(j.id)).sort((a,b)=>b.ended-a.ended):[]
  const summary=recent.find(j=>j.ended+duration(j,true)>stamp)
  if(recent.length){
    // Schedule just the next visible boundary, including expiry after reload.
    const until=recent.reduce((due,j)=>Math.min(due,j.ended+duration(j)),
      summary?summary.ended+duration(summary,true):Infinity)
    expiry=setTimeout(()=>{if(s.ws?.personal.notch)draw()},Math.max(1,until-stamp+1))
  }
  const work=jobs.filter(j=>['queued','running'].includes(j.status))
  const live=p.live?work:[]
  const visible=[...pending,...live,...recent]
  if(temporary && temporary!=='preview'){
    const latest=get(temporary.id)
    if(!p.dropCards||!latest||temporary.version!==latest.version||hiddenIDs.has(latest.id)||!shouldNotify(latest))clearCard()
    else temporary=latest
  }
  // A recording always shows.
  if(!s.notch&&!temporary&&!p.showIdle&&!s.recording&&(!visible.length||paused()))return ''
  const mirrored=!!s.presenting?.mirrored
  const compact=p.discreet||paused()||mirrored
  const resting=p.rest==='Mercury'?face(lead(),17):mark(16)
  const first=pending[0]||live[0]||summary
  const hidden=mirrored?'Your screen is being shared, so this only says that '+(work.length?'work is going on.':'nothing is running.'):
    p.discreet?'Details are hidden':paused()?'Notifications paused':''
  const left=removed.length?`<div class="line notch-left"><p>${removed.length===1?'1 thing still needs you.':removed.length+' things still need you.'}</p>
    ${button('Open','go','canvas','btn')}</div>`:'<p>No current activity</p>'
  // Work that was approved and has not happened yet keeps its Undo, even when live work is not shown.
  const held=jobs.filter(j=>j.sendAt&&mine(j)&&!visible.includes(j)).map(waitingToGo).join('')
  const content=hidden?`<p>${hidden}</p>`:
    (visible.length?visible.map(entry).join(''):left)+held+dismissedList(removed)
  const drop=!s.notch && temporary && (temporary==='preview'||!compact)
  const suggestion=hintCard()
  const label=compact&&!s.recording?(work.length?'Working':icon('Ellipsis',18)):restingLabel(pending,live,summary)
  return `<div class="notch ${s.notch||drop||suggestion?'open':''}" style="--nw:${284*p.notchWidth/100}px;--nh:${33*p.notchHeight/100}px">
    ${button(`${!compact&&!pending.length&&atWork(live).length>1?atWork(live).slice(0,3).map(id=>face(get(id),18)).join(''):
      first&&!compact?face(get(first.agent||first.lead),18):resting}<span class="fill"></span>${label}`,'notch','','notch-trigger',`aria-label="Agent activity" aria-expanded="${s.notch}" ${p.notchShortcut?'aria-keyshortcuts="'+h(p.notchKey)+'"':''} ${!compact&&pending.length?'aria-description="'+pending.length+' waiting"':''}`)}
    ${s.notch?`<div class="notch-content" data-scroll="notch">${suggestion}${content}<div class="line">${outside?button('Talk','talk-start','','quiet'):''}${outside&&offered('dictation')?button(s.recording?'Stop recording':'Record','record','toggle','quiet'):''}${button('Canvas','go','canvas','quiet')}${button('Notch settings','go','settings/notch','quiet')}</div></div>`:
      drop?`<div class="notch-content" role="status">${card(temporary,true)}</div>`:
      suggestion?`<div class="notch-content">${suggestion}</div>`:''}</div>`
}
on('dismiss-update',id=>preference('member',{dismissed:[...s.ws.member.dismissed,id].slice(-200)}))
on('notch',()=>{
  clearCard()
  clearTimeout(hover)
  if(!s.notch)returnFocus=document.activeElement?.dataset.focus
  s.notch=!s.notch
  draw()
  const back=returnFocus&&!s.notch?document.querySelector('[data-focus="'+CSS.escape(returnFocus)+'"]'):null
  ;(back||$('.notch-trigger'))?.focus({preventScroll:true})
})
document.addEventListener('keydown',e=>{
  if(e.defaultPrevented||$('#dialog[open]')||!here()||!s.ws?.personal.notch||!offered('notch'))return
  if(matchesNotch(e,s.ws.personal)||(e.key==='Escape'&&s.notch)){
    e.preventDefault()
    guard(fire)('notch')
  }else if(e.key==='Escape'&&temporary){
    e.preventDefault()
    guard(fire)('notch-hide')
  }
})
document.addEventListener('pointerover',e=>{
  if(!e.target.closest('.notch') || s.notch || temporary)return
  clearTimeout(hover)
  hover=setTimeout(()=>{if($('.notch:hover')&&!s.notch){s.notch=true;draw()}},260)
})
document.addEventListener('pointerdown',e=>{
  if((s.notch||temporary)&&!e.target.closest('.notch,#popover,dialog')) {
    clearCard()
    s.notch=false
    // Keep the outside click's original target alive.
    $('.notch-content')?.remove()
    $('.notch')?.classList.remove('open')
    $('.notch-trigger')?.setAttribute('aria-expanded','false')
  }
})
document.addEventListener('job-state',e=>{
  const j=e.detail,p=s.ws.personal
  if(!here()||!p.notch)return
  // While the screen is on show, only what needs a yes comes down.
  const needsYes=j.status==='waiting'&&['approval','room','draft'].includes(j.wait)
  if((s.presenting?.mirrored||s.presenting?.fullScreen)&&!needsYes)return
  // Above other apps a card is as loud as a banner, so it keeps the same quiet hours.
  if(!(floats?s.front||quietNow(p):document.hasFocus())&&dropInWindow(j)&&shouldNotify(j))showCard(j)
})
