// Both sides of the Mac app: what the workspace tells it, and what its floating
// windows draw. A browser runs none of this.
import * as mac from '../native.ts'
import {floats} from './native-host.js'
import {s,all,get,lead,runs,waiting,mine,mainThread,afterDraw,draw,navigate,preference,refresh} from './state.js'
import {$,$$,h,ib,on,fire,guard,button,toast} from './ui.js'
import {composer,focusComposer,messages} from './conversation.js'
import {forever,noticeTarget,paused} from './notifications.js'
import {tomorrowAtNine} from './time.js'
import {askKey,describeKey} from './shortcuts.js'
import {access,clicked} from './native-notices.js'
import {reading,discoveryStatus} from './discovery.js'
import {codingReading,codingStatus} from './coding-chats.js'
import {face} from './icons.js'

// The menu bar, the app icon and the shortcuts follow the workspace.
const title=item=>item.kind==='roomTask'||item.kind==='todo'?item.title:item.kind==='noteCheck'?item.field:
  item.kind==='workflowProposal'?item.spec.name:item.agentName+' · '+(item.question||item.prompt)
export function desk() {
  const p=s.ws?.personal
  if(!p)return {dock:null,notch:false,notchKey:null,askKey:null,askBeforeQuitting:true,badge:0,waiting:[],working:[],paused:false}
  const list=items=>items.map(item=>({id:item.id,title:p.discreet?'Details are hidden':title(item).replace(/\s+/g,' ').slice(0,120)}))
  const needs=waiting()
  return {
    dock:p.dock?p.edge:null,notch:p.notch,notchKey:p.notchShortcut?p.notchKey:null,askKey,
    askBeforeQuitting:p.quitWarning,badge:p.count&&!p.discreet?needs.length:0,
    waiting:list(needs),working:[...list(runs().filter(j=>mine(j)&&['queued','running'].includes(j.status))),
      ...reading()?[{id:'findagents',title:discoveryStatus()}]:[],
      ...codingReading()?[{id:'codingchats',title:codingStatus()}]:[]],
    paused:paused()
  }
}
let told='',refused=''
async function tell() {
  const next=desk(),text=JSON.stringify(next)
  if(text===told)return
  told=text
  const taken=await mac.sync(next)
  if(taken===mac.unavailable||taken.join()===refused)return
  refused=taken.join()
  if(refused)toast('Another app uses '+taken.map(describeKey).join(' and ')+'. Choose another shortcut in Settings.',true)
}

const pauses={hour:()=>Date.now()+3600000,tomorrow:tomorrowAtNine,always:()=>forever,off:()=>0}
// Reads that are not runs, listed beside them.
const readers={findagents:'find-agents',codingchats:'coding-chats'}
async function open(id) {
  if(readers[id])return fire(readers[id])
  if(!get(id))await refresh()
  const item=get(id)
  if(item)return fire(noticeTarget(item),id)
  toast('This is no longer here.',true)
}
const workspace={
  show:({id})=>id.startsWith('alert:')?navigate('mind/automations/alerts'):clicked(id)||open(id.split('-').at(-1)),
  go:({route})=>navigate(route),
  pause:({until})=>preference('personal',{pause:pauses[until]()}),
  closed:async()=>await access()==='granted'&&
    mac.notify({id:'closed',title:'Mercury is still running',body:'Open it from the menu bar. Your agents keep working.'}),
  inset:({left})=>document.documentElement.style.setProperty('--window-inset',left+'px'),
  downloaded:({path,done})=>done?saved(path):toast('The download did not finish.',true)
}
function saved(path) {
  toast('Saved to your Downloads folder.')
  if(path)$('#alerts').lastElementChild?.insertAdjacentHTML('beforeend',' '+button('Show in Finder','reveal',path,'link'))
}
on('reveal',path=>mac.reveal(path))

// Clicks reach the app behind a floating window wherever it shows nothing.
const parts='.agent-dock,.float-chat,.notch,.ask,#popover,dialog[open],#alerts>*'
let shown=''
function report() {
  const rects=$$(parts).map(el=>el.getBoundingClientRect()).filter(r=>r.width&&r.height)
    .map(({x,y,width,height})=>({x,y,width,height}))
  const text=JSON.stringify(rects)
  if(text===shown)return
  shown=text
  guard(mac.surface)(rects)
}

// macOS sends no pointer movement to a window without the keyboard, so the app
// reports it and the page shows it.
let under=null
function point({inside,x,y}) {
  document.documentElement.classList.toggle('pointed',inside)
  const el=inside?document.elementFromPoint(x,y)?.closest('button'):null
  if(el===under)return
  under?.removeAttribute('data-pointed')
  under?.dispatchEvent(new PointerEvent('pointerout',{bubbles:true}))
  el?.setAttribute('data-pointed','')
  el?.dispatchEvent(new PointerEvent('pointerover',{bubbles:true}))
  under=el
}

let near=0,typed=false
function openNotch(truth) {
  if(!!s.notch!==truth)return fire('notch')
}
const windows={
  dock:{pointer:point},
  notch:{
    pointer(signal) {
      point(signal)
      clearTimeout(near)
      if(!s.ws)return
      if(signal.inside&&!s.notch)near=setTimeout(guard(()=>openNotch(true)),260)
      if(!signal.inside&&s.notch&&!typed)near=setTimeout(guard(()=>openNotch(false)),400)
    },
    toggle() {
      if(!s.ws)return
      clearTimeout(near)
      typed=true
      return fire('notch')
    },
    test:()=>fire('notch-preview'),
    front({front}) {s.front=front},
    displays:measure
  },
  ask:{
    pointer:point,
    asked() {
      s.asked=Date.now()
      if(!s.ws)return
      draw()
      focusComposer(mainThread(lead().id)?.id,'ask')
    }
  }
}

/** The notch window grows out of the camera housing, or hangs below the menu bar without one. */
async function measure() {
  const list=await mac.displays()
  if(list===mac.unavailable)return
  const {menuBar,notch}=list.find(d=>d.notch)||list[0]||{}
  const css=document.documentElement.style
  css.setProperty('--camera',(notch?.width||0)+'px')
  css.setProperty('--camera-height',(notch?.height||0)+'px')
  css.setProperty('--below',notch?'0px':(menuBar||0)+4+'px')
  document.documentElement.classList.toggle('capsule',!notch)
}

export function ask() {
  const agent=lead(),thread=mainThread(agent.id)
  if(!thread)return ''
  const recent=all('job').some(j=>j.thread===thread.id&&j.created>=(s.asked||0))
  return `<section class="ask" aria-label="Ask ${h(agent.name)}">
    <header>${face(agent,20)}<strong class="clip fill">${h(agent.name)}</strong>
      ${ib('Maximize2','Open in Mercury','agent',agent.id,'',15)}${ib('X','Close','ask-close','','',16)}</header>
    ${recent?messages(thread,'ask',s.asked):''}${composer(thread,'ask')}</section>`
}
on('ask-close',()=>mac.letGo())

if(mac.view==='main') {
  document.documentElement.style.setProperty('--window-inset',mac.inset+'px')
  document.documentElement.classList.add('native')
  mac.onSignal(guard(signal=>workspace[signal.type]?.(signal)))
  afterDraw(guard(tell))
} else if(floats) {
  mac.onSignal(guard(signal=>windows[mac.view][signal.type]?.(signal)))
  if(mac.view==='notch')guard(measure)()
  // A dialog or menu can open without a redraw, and a transition moves things after one.
  new MutationObserver(report).observe(document.body,{subtree:true,childList:true,attributeFilter:['class','style','open','hidden']})
  for(const type of ['transitionend','animationend'])document.addEventListener(type,report)
  window.addEventListener('resize',report)
  afterDraw(report)
  if(mac.view==='notch')afterDraw(()=>{
    if(!typed||s.notch)return
    typed=false
    guard(mac.letGo)()
  })
  document.addEventListener('keydown',event=>{
    if(event.key!=='Escape'||event.defaultPrevented||$('#dialog[open]')||$('#popover'))return
    if(mac.view==='ask')guard(mac.letGo)()
  })
  // The person went to another app.
  window.addEventListener('blur',()=>{
    typed=false
    if(!s.ws)return
    if(mac.view==='notch'&&s.notch)guard(openNotch)(false)
    if(mac.view==='dock'&&s.float)guard(fire)('float-close',s.float)
  })
}
