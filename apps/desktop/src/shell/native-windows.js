// Both sides of the Mac app: what the workspace tells it, and what its floating
// windows draw. A browser runs none of this.
import * as mac from '../native.ts'
import {floats} from './native-host.js'
import {s,all,get,lead,runs,waiting,mine,mainThread,afterDraw,draw,navigate,preference,refresh,draft} from './state.js'
import {$,$$,h,ib,on,fire,guard,button,toast,dialog} from './ui.js'
import {api,upload} from './api.js'
import {composer,focusComposer,messages} from './conversation.js'
import {forever,noticeTarget,paused} from './notifications.js'
import {tomorrowAtNine} from './time.js'
import {askKey,captureKey,recordKey,describeKey} from './shortcuts.js'
import {talk} from './talk.js'
import {callHelp,focusCall} from './call.js'
import {capturePanel,startCapture} from './capture.js'
import {access,clicked} from './native-notices.js'
import {reading,discoveryStatus} from './discovery.js'
import {codingReading,codingStatus} from './coding-chats.js'
import {face,icon} from './icons.js'

// The menu bar, the app icon and the shortcuts follow the workspace.
const title=item=>item.kind==='roomTask'||item.kind==='todo'?item.title:item.kind==='noteCheck'?item.field:item.kind==='stillTrue'?item.title:
  item.kind==='workflowProposal'?item.spec.name:item.agentName+' · '+(item.question||item.prompt)
export function desk() {
  const p=s.ws?.personal
  if(!p)return {dock:null,notch:false,notchKey:null,askKey:null,recordKey:null,captureKey:null,askBeforeQuitting:true,badge:0,waiting:[],working:[],paused:false,
    notchShown:false,glass:false,icon:'',dockDisplay:'',notchDisplay:'',notchEvery:false,noticeCalls:false}
  const hidden=p.discreet||s.presenting?.mirrored
  const list=items=>items.map(item=>({id:item.id,title:hidden?'Details are hidden':title(item).replace(/\s+/g,' ').slice(0,120)}))
  const needs=waiting()
  // A notch or dock kept inside the window has no window of its own.
  const floating=p.notch&&p.notchPlace!=='Window'
  return {
    dock:p.dock&&p.dockPlace!=='Window'?p.edge:null,notch:floating,
    notchKey:floating&&p.notchShortcut?p.notchKey:null,askKey:askKey(p),recordKey:recordKey(p),captureKey:captureKey(p),
    askBeforeQuitting:p.quitWarning,badge:p.count&&!p.discreet?needs.length:0,
    waiting:list(needs),working:[...list(runs().filter(j=>mine(j)&&['queued','running'].includes(j.status))),
      ...reading()?[{id:'findagents',title:discoveryStatus()}]:[],
      ...codingReading()?[{id:'codingchats',title:codingStatus()}]:[]],
    paused:paused(),notchShown:!!p.notch,glass:p.glass!==false&&p.look!=='Light',icon:p.icon||'',
    dockDisplay:p.dockDisplay||'',notchDisplay:p.notchDisplay||'',notchEvery:!!p.notchEvery,noticeCalls:!!p.noticeCalls
  }
}
let told='',sending
function tell() {
  const next=desk(),text=JSON.stringify(next)
  if(text===told)return sending
  told=text
  return sending=send(next)
}
async function send(next) {
  // A company's window has only this number to say.
  await mac.badge(next.badge)
  const taken=await mac.sync(next)
  if(taken===mac.unavailable||taken.join()===(s.taken||[]).join())return
  // Settings marks these until macOS accepts them.
  s.taken=taken
  draw()
  if(taken.length)toast('Another app uses '+taken.map(describeKey).join(' and ')+'. Choose another shortcut in Settings.',true)
}

/** The link that started Mercury, kept until there is a workspace to look in. */
let later
function openLater() {
  if(!later||!s.ws)return
  const link=later
  later=null
  guard(openLink)(link)
}
/** A `mercury://` address only ever shows what it names. */
async function openLink({kind,id}) {
  if(!s.ws){
    later={kind,id}
    return
  }
  if(!get(id))await refresh()
  const item=get(id)
  if(kind==='chat'){
    if(item?.kind==='thread')return navigate('agents/'+item.target+'/'+item.id)
    if(item?.kind==='agent'||item?.kind==='room')return navigate('agents/'+item.id)
  }else if(kind==='page'){
    if(item?.kind==='page')return navigate('pages/'+item.id)
  }else if(['job','todo','roomTask','noteCheck','stillTrue','workflowProposal','decision'].includes(item?.kind))return fire(noticeTarget(item),id)
  toast('This is no longer here.',true)
}
function presenting({mirrored,fullScreen}) {
  // A page that loads is told again what it may know already.
  if(s.presenting?.mirrored===mirrored&&s.presenting?.fullScreen===fullScreen)return
  s.presenting={mirrored,fullScreen}
  if(s.ws)draw()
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
  talk:()=>talk(),
  show:({id})=>id.startsWith('alert:')?navigate('mind/automations/alerts'):clicked(id)||open(id.split('-').at(-1)),
  go:({route})=>navigate(route),
  pause:({until})=>preference('personal',{pause:pauses[until]()}),
  closed:async()=>{
    // The window is hidden now, so this is what the person finds when it opens again.
    if(!$('#dialog[open]'))dialog('Mercury keeps running',`<p class="dialog-hint">Closing the window does not quit. Your agents keep working, and Mercury stays in the menu bar. To stop it, choose Quit Mercury there.</p>
      <footer class="form-end">${button('OK','dismiss','','primary')}</footer>`,{form:false})
    if(await access()==='granted')
      await mac.notify({id:'closed',title:'Mercury is still running',body:'Open it from the menu bar. Your agents keep working.'})
  },
  link:openLink,
  stopAsking:async()=>{
    await preference('personal',{quitWarning:false})
    await tell()
    await mac.quit()
  },
  notch:({on})=>preference('personal',{notch:on}),
  recording:taped,
  toggle:()=>fire('notch'),
  help:({page})=>fire(page==='new'?'whats-new':'guide'),
  glass:({on})=>document.documentElement.toggleAttribute('data-glass',on),
  presenting,
  inset:({left})=>document.documentElement.style.setProperty('--window-inset',left+'px'),
  downloaded:({path,done})=>done?saved(path):toast('The download did not finish.',true)
}
function saved(path) {
  toast('Saved to your Downloads folder.')
  if(path)$('#alerts').lastElementChild?.insertAdjacentHTML('beforeend',' '+button('Show in Finder','reveal',path,'link'))
}
on('reveal',path=>mac.reveal(path))

// Clicks reach the app behind a floating window wherever it shows nothing.
const parts='.agent-dock,.float-chat,.notch,.talk,.ask,#popover,dialog[open],#alerts>*'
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
/** The notch shows that a recording runs, and its time. */
function taped(signal) {
  s.recording=signal.on?signal:null
  if(s.ws)draw()
}
on('record',action=>mac.record(action))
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
    recording:taped,
    front({front}) {s.front=front},
    presenting,
    displays:measure
  },
  ask:{
    pointer:point,
    recording:taped,
    presenting,
    capture:({text})=>startCapture(text),
    asked({key}) {
      s.capture=false
      s.asked=Date.now()
      if(!s.ws)return
      draw()
      // In a call the key asks about the call. With its words hidden there is only the message box.
      if(s.recording&&focusCall())return
      focusComposer(mainThread(lead().id)?.id,'ask')
      // The choice to listen is about the key. A menu opens the window to type in. A recording never
      // starts a conversation: it would listen and read its reply aloud in the middle of the call.
      if(key&&!s.recording&&s.ws.personal.talkStart==='Listening')return talk()
    }
  }
}

/** The notch window grows out of the camera housing, or hangs below the menu bar without one. */
async function measure() {
  const list=await mac.displays()
  if(list===mac.unavailable)return
  const {menuBar,notch}=list.find(d=>d.here)||list.find(d=>d.notch)||list[0]||{}
  const css=document.documentElement.style
  css.setProperty('--camera',(notch?.width||0)+'px')
  css.setProperty('--camera-height',(notch?.height||0)+'px')
  // Without a camera housing the capsule sits inside the menu bar.
  css.setProperty('--below',notch?'0px':'2px')
  css.setProperty('--capsule-height',Math.max((menuBar||28)-4,20)+'px')
  document.documentElement.classList.toggle('capsule',!notch)
}

export function ask() {
  if(s.capture)return capturePanel()
  const agent=lead(),thread=mainThread(agent.id)
  if(!thread)return ''
  const recent=all('job').some(j=>j.thread===thread.id&&j.created>=(s.asked||0))
  return `<section class="ask" aria-label="Ask ${h(agent.name)}">
    <header>${face(agent,20)}<strong class="clip fill">${h(agent.name)}</strong>
      ${ib('Maximize2','Open in Mercury','agent',agent.id,'',15)}${ib('X','Close','ask-close','','',16)}</header>
    ${callHelp()}${recent?messages(thread,'ask',s.asked):''}${composer(thread,'ask')}
    <div class="ask-capture flex">${button(icon('StickyNote',14)+'Save as note','ask-note',thread.id,'quiet')}
      ${button(icon('Paperclip',14)+'Attach a file','ask-attach',thread.id,'quiet')}</div></section>`
}
on('ask-close',()=>mac.letGo())
on('ask-note',async id=>{
  const text=draft(id).text.trim()
  if(!text)return toast('Type something first.')
  await api('notes',{title:text.split('\n')[0].slice(0,80),body:text})
  draft(id).text=''
  draw()
  toast('Saved to your notes.')
})
// The picker's input stays out of the page: a redraw would replace it, and its choice would be lost.
on('ask-attach',async id=>{
  await mac.keepOpen(true)
  const input=document.createElement('input')
  input.type='file'
  input.oncancel=guard(()=>mac.keepOpen(false))
  input.onchange=guard(()=>attachTo(id,input.files[0]))
  input.click()
})
async function attachTo(id,file) {
  const thread=get(id)
  try{
    if(!file)return
    const record=await upload(s.ws.id,file,{purpose:'chat',scope:thread.scope,room:thread.room})
    await refresh()
    draft(id).attachments.push(record.id)
    draw()
  }finally{
    await mac.keepOpen(false)
  }
}
// A press in a floating window is felt on the trackpad.
if(floats)document.addEventListener('pointerdown',event=>{
  if(event.target.closest?.('.notch button'))guard(mac.tap)()
},true)

if(mac.view==='main') {
  document.documentElement.style.setProperty('--window-inset',mac.inset+'px')
  document.documentElement.classList.add('native')
  mac.onSignal(guard(signal=>workspace[signal.type]?.(signal)))
  afterDraw(guard(tell))
  afterDraw(openLater)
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
