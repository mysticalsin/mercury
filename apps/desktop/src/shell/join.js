// The page a one-time link opens. The secret stands after # and leaves the address bar at once.
// It is kept in memory only, and only the Join button uses it up.
import {door,followLook,deviceName,enter,h,field,show,send,failure} from './door.js'

followLook()
let code=''
function takeCode(){
  const found=location.hash.slice(1)
  if(location.hash)history.replaceState(null,'',location.pathname+location.search)
  if(found)code=found
  return !!found
}

function form(link){
  const owner=link.for==='owner'
  const rooms=(link.workspaces||[]).join(', ')
  const main=show(`<h1>${owner?'Set up this server':rooms?'Join '+h(rooms):'Choose your password'}</h1>
    <p>${owner?'You are the first here, so you become the owner of this server.':'This link is for '+h(link.address)+'.'}</p>
    <form>${failure}
      ${owner?field('Email address','address','type="email" required maxlength="200" autocomplete="username" autofocus'):
        field('Email address','address','type="email" readonly autocomplete="username"',link.address)}
      ${field('Your name','name','required maxlength="80" autocomplete="name"',link.name||'')}
      ${field('New password','password','type="password" required minlength="12" maxlength="200" autocomplete="new-password" aria-describedby="rule"'+(owner?'':' autofocus'))}
      <small id="rule">At least 12 characters.</small>
      <label class="check"><input type="checkbox" data-reveal> Show password</label>
      <button type="submit" class="primary">Join</button>
    </form>`)
  const box=main.querySelector('form')
  box.querySelector('[data-reveal]').onchange=event=>{box.elements.password.type=event.target.checked?'text':'password'}
  send(box,async({address,name,password})=>{
    await door('door/join',{code,...(owner?{address}:{}),name,password,device:deviceName()})
    code=''
    enter()
  })
}

async function open(){
  if(!code)return show(`<h1>This link is not complete</h1><p>Copy the whole link again, or ask whoever sent it for a new one.</p>
    <p><a href="/sign-in">Sign in instead</a></p>`)
  try{form(await door('door/link',{code}))}
  catch(problem){
    show(`<h1>This link cannot be used</h1><p role="alert">${h(problem.message)}</p>
      <p><a href="/sign-in">Sign in instead</a></p>`)
  }
}
// Another link pasted into the same tab.
window.addEventListener('hashchange',()=>{if(takeCode())open()})
takeCode()
open()
