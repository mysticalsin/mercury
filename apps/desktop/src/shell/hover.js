// Hover: control of this Mac by a typed request. The server holds every rule. This page shows
// what Hover may see and do, what it wants to do next, and always a way to stop it.
import {api} from './api.js'
import {s,draw} from './state.js'
import {$,on,guard,h,button} from './ui.js'
import {block,setting,muted} from './settings-ui.js'

let status=null, history=null, problem='', draft='', loading=false, timer=0
// A new card cannot be answered at once, so a double click on one never approves the next.
let asked='', readyAt=0
const WAIT=700
const shown=()=>s.page==='settings'&&s.id==='hover'

async function load(){
  if(loading)return
  loading=true
  clearTimeout(timer)
  try{
    status=await api('hover')
    problem=''
    if(status.pending&&status.pending.nonce!==asked){
      asked=status.pending.nonce
      readyAt=Date.now()+WAIT
      setTimeout(()=>shown()&&draw(),WAIT+20)
    }
  }catch(error){problem=error.message}
  loading=false
  if(!shown())return
  draw()
  // The event stream says when something changed. This covers a stream that dropped.
  if(status?.running)timer=setTimeout(load,1000)
}
async function send(path,body={}){
  const result=await api('hover/'+path,body)
  if(result.enabled!==undefined)status=result
  await load()
  draw()
  return result
}
window.addEventListener('hover-changed',()=>{if(shown())load()})
window.addEventListener('workspace-changing',()=>{status=history=null})

const permissions=[
  ['accessibility','Accessibility','Read the buttons and fields of the window in front, and click or type after you say yes.'],
  ['capture','Screen Recording','Take a picture of the window in memory to read words drawn in it. Hover never keeps or sends it.'],
  ['monitor','Input Monitoring','Pause when you use the mouse or keyboard, and stop when you press Escape twice.']
]
function approval(card){
  return `<div class="card stack" role="alertdialog" aria-label="Hover asks first">
    <h3>Hover asks first: ${h(card.label)}</h3><p style="white-space:pre-wrap">${h(card.details)}</p><small>${h(card.reason)}. It is checked again before it runs. Leave the mouse still after saying yes.</small>
    <div class="flex end">${button('Don’t do it','hover-deny',card.nonce,'quiet')}${button('Do it once','hover-approve',card.nonce,'primary',Date.now()<readyAt?'disabled':'')}</div></div>`
}
function requests(){
  const state=status.pending?'Waiting for your answer':status.state==='paused'?'Paused because you used the mouse or keyboard':status.running?'Working':'Ready'
  const steps=status.steps.map(step=>`<li>${h(step.message)}${step.reason?` <small>${h(step.reason)}</small>`:''}</li>`).join('')
  return block('Ask Hover',
    `<form id="hover-ask" class="setting-row"><input class="fill" name="text" value="${h(draft)}" maxlength="4000" required autocomplete="off" data-focus="hover-text" aria-label="What Hover should do" placeholder="Open Calculator, volume down, click Reply…">
      <button class="primary" type="submit" ${status.running?'disabled':''}>Ask</button></form>`+
    `<div class="setting-row" aria-live="polite"><div class="fill"><h4>${state}</h4>
      ${status.answer?`<p style="white-space:pre-wrap">${h(status.answer)}</p>`:''}
      ${status.error?`<p class="danger" role="alert">${h(status.error)}</p>`:''}
      ${steps?`<ol aria-label="Steps">${steps}</ol>`:''}</div>
      ${status.state==='paused'?button('Resume','hover-resume','','primary'):''}${status.running?button('Stop','hover-stop','','btn danger'):''}</div>`+
    (status.pending?approval(status.pending):''),'','','',
    'If Mercury is in front when Hover needs the screen, it waits 15 seconds for you to switch to the other window.')
}
function setup(){
  const granted=status.permissions||{}
  return block('Model',setting('Thinks with',status.onDeviceOnly?
      'On-device only is on. Only a model on this Mac is used.':'The words Hover reads in a window are sent to this model.',
      `<select data-hover-model aria-label="Hover model"><option value="">Choose a model…</option>${status.models.map(m=>
        `<option value="${h(m)}" ${m===status.model?'selected':''}>${h(m)}</option>`).join('')}</select>`))+
    block('macOS permissions',status.supported?permissions.map(([kind,label,use])=>setting(label,use,
      granted[kind]?muted('Allowed'):button('Allow…','hover-permission',kind,'btn'))).join(''):
      setting('Screen control','Hover controls a Mac. This computer can’t be controlled.',muted('Unavailable')))
}
function log(){
  return block('What Hover did',(history?
    (history.length?history.slice().reverse().map(e=>setting(e.message,[e.phase,e.reason,e.at].filter(Boolean).join(' · '))).join(''):
      setting('Nothing yet','')):setting('History','Kept on this Mac, for you alone.',button('Show','hover-history','','btn')))+
    setting('Delete what Hover keeps','Removes its history, the conversation and everything you asked it to remember.',button('Delete','hover-clear','','quiet danger')))
}
export function hoverSettings(){
  if(!status&&!loading&&!problem)queueMicrotask(load)
  if(!status)return block('Hover',setting(problem?'Hover can’t be reached':'Loading…',problem,problem?button('Retry','hover-retry','','btn'):''))
  const power=status.enabled?button('Turn off','hover-off','','btn'):button('Turn on Hover','hover-start','','primary',status.available&&!status.forbidden?'':'disabled')
  const limits=status.forbidden?'':[
    ['What it never reads','Password managers and web vaults it knows, private browser windows, Notes, terminals, code editors, protected fields and Mercury itself. A vault you host yourself cannot be recognized, so keep it closed while Hover works.'],
    ['How it reads words','It takes a picture of the window in memory, and never keeps or sends it.'],
    ['What it never does','With or without a yes, it never empties the trash, erases, closes or quits apps, or touches passwords, security settings, terminals or login windows.'],
    ['Your agents','A private agent you tick “Use other apps on this Mac” for can press, type, choose, use menus, scroll and open apps from your private chat with it. It shows its plan and asks before each step.'],
    ['A question from macOS','The first change to dark or light mode makes macOS ask you to let Mercury control System Events.'],
  ].map(([name,words])=>setting(name,words)).join('')
  return block('Hover',setting(status.enabled?'Hover is on':'Hover is off',status.forbidden?'Set by your organization.':
    'It reads the window in front and, after you say yes each time, clicks, types, opens apps and changes Mac settings such as volume.',power)+limits)+
    (status.enabled?requests()+setup()+log():'')+
    block('Not part of Hover',setting('Phone and more',
      'Hover takes typed requests only and does not answer to “Hey Mercury”. To talk with Mercury by voice, open Settings, Mercury. The phone companion, Browser Guard, opening web addresses, web research and image making are not switched on. No phone or network connection to Hover is opened.'))
}

on('hover-start',()=>send('start'))
on('hover-off',()=>{history=null;return send('off')})
on('hover-stop',()=>send('stop'))
on('hover-approve',nonce=>nonce===asked&&Date.now()<readyAt?undefined:send('approve',{nonce}))
on('hover-resume',()=>send('resume'))
on('hover-deny',nonce=>send('deny',{nonce}))
on('hover-permission',kind=>send('permissions',{kind}))
on('hover-retry',()=>{problem='';return load()})
on('hover-history',async ()=>{history=await api('hover/history');draw()})
on('hover-clear',async ()=>{
  if(!confirm('Delete Hover’s history, conversation and memories? This can’t be undone.'))return
  await send('history/clear')
  history=[]
  draw()
})
document.addEventListener('input',e=>{if(e.target.closest?.('#hover-ask'))draft=e.target.value})
document.addEventListener('submit',guard(async e=>{
  if(e.target.id!=='hover-ask')return
  e.preventDefault()
  const text=draft.trim()
  if(!text)return
  await send('ask',{text})
  draft=''
  const input=$('#hover-ask input')
  if(input)input.value=''
}))
document.addEventListener('change',guard(async e=>{
  if(e.target.matches?.('[data-hover-model]'))await send('settings',{model:e.target.value})
}))
