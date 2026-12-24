// "Ask for Touch ID to open Mercury": off at first. It covers the window when Mercury opens and
// after a pause, and macOS asks. A Mac without Touch ID asks for the person's password.
import {can,confirm} from '../native.ts'
import {offered} from '../place.ts'
import {floats} from './native-host.js'
import {s,afterDraw} from './state.js'
import {guard} from './ui.js'

export const PAUSE=5*60_000

const wanted=()=>!floats&&offered('appLock')&&can('confirm')&&!!s.ws?.personal.appLock
let cover=null,started=false,asking=false,last=Date.now(),timer

async function ask(){
  if(asking||!cover)return
  asking=true
  const said=cover.querySelector('[role="status"]')
  said.textContent=''
  try{
    if(await confirm('open your notes',true)===true){
      const box=cover
      cover=null
      box.close()
      box.remove()
      wait()
    }else said.textContent='Not confirmed. Mercury stays closed.'
  }finally{asking=false}
}
function lock(){
  if(cover||!wanted())return
  clearTimeout(timer)
  const box=cover=document.createElement('dialog')
  box.id='app-lock'
  box.setAttribute('aria-label','Mercury is closed')
  // Nothing behind it is to be read.
  box.style.cssText='position:fixed;inset:0;width:100vw;height:100vh;max-width:none;max-height:none;margin:0;border:0;background:var(--canvas,Canvas);color:inherit'
  box.innerHTML=`<div style="height:100%;display:grid;place-content:center;justify-items:center;gap:12px;text-align:center">
    <h2>Mercury is closed</h2>
    <p>Use Touch ID or your Mac’s password to open it.</p>
    <p role="status"></p>
    <button type="button" class="primary">Open Mercury</button></div>`
  box.addEventListener('cancel',event=>event.preventDefault())
  box.addEventListener('close',()=>{if(cover===box)box.showModal()})
  box.querySelector('button').addEventListener('click',guard(ask))
  document.body.append(box)
  box.showModal()
  if(!document.hidden)guard(ask)()
}
function wait(){
  clearTimeout(timer)
  last=Date.now()
  if(wanted())timer=setTimeout(lock,PAUSE)
}
function used(){
  if(cover||document.hidden)return
  // A computer that slept runs no timers, so the time is looked at too.
  if(Date.now()-last>=PAUSE&&wanted())return lock()
  wait()
}
// No shortcut works behind the cover. Its button still takes Enter, Space and Tab.
for(const name of ['keydown','keyup'])window.addEventListener(name,event=>{if(cover)event.stopImmediatePropagation()},true)
// A box that something else opens would lie above the cover, so the cover goes on top again.
new MutationObserver(changes=>{
  if(!cover||!changes.some(({target})=>target!==cover&&target.matches('dialog[open]')))return
  cover.close()
  cover.showModal()
}).observe(document.documentElement,{subtree:true,attributes:true,attributeFilter:['open']})
for(const name of ['pointerdown','keydown','focus'])window.addEventListener(name,used,true)
document.addEventListener('visibilitychange',used)
afterDraw(()=>{
  if(!s.ws)return
  if(started){
    if(wanted()&&!timer)wait()
    return
  }
  started=true
  if(wanted())lock()
  else wait()
})
