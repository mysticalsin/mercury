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
  const reset=!owner&&!rooms
  const main=show(`<h1>${owner?'Set up this server':rooms?'Join '+h(rooms):'Choose your password'}</h1>
    <p>${owner?'You are the first here, so you become the owner of this server.':'This link is for '+h(link.address)+'.'}</p>
    <form>${failure}
      ${owner?field('Email address','address','type="email" required maxlength="200" autocomplete="username" autofocus'):
        field('Email address','address','type="email" readonly autocomplete="username"',link.address)}
      ${reset?'':field('Your name','name','required maxlength="80" autocomplete="name"',link.name||'')}
      ${field('New password','password','type="password" required minlength="12" maxlength="200" autocomplete="new-password" aria-describedby="rule"'+(owner?'':' autofocus'))}
      <small id="rule">At least 12 characters.</small>
      <label class="check"><input type="checkbox" data-reveal> Show password</label>
      <button type="submit" class="primary">${owner||rooms?'Join':'Set password'}</button>
    </form>`+(owner?'<p><button type="button" data-restore>Restore from a backup</button></p>':''))
  const restore=main.querySelector('[data-restore]')
  if(restore)restore.onclick=restoreForm
  const box=main.querySelector('form')
  box.querySelector('[data-reveal]').onchange=event=>{box.elements.password.type=event.target.checked?'text':'password'}
  send(box,async({address,name,password})=>{
    const finalName=reset?(link.name||''):name
    await door('door/join',{code,...(owner?{address}:{}),name:finalName,password,device:deviceName()})
    code=''
    enter()
  })
}

// Only on a new server, with the link for its first owner.
function restoreForm(){
  const main=show(`<h1>Restore from a backup</h1>
    <p>Pick the newest backup file and paste the backup key. Everything comes back as it was then, and everybody signs in again.</p>
    <form>${failure}
      <label class="field">Backup file<input name="file" type="file" accept=".mercurybackup" required autofocus></label>
      ${field('Backup key','key','required autocomplete="off" spellcheck="false"')}
      <button type="submit" class="primary">Restore</button>
    </form>
    <p role="status" data-wait></p>`)
  const box=main.querySelector('form')
  send(box,async({key})=>{
    const file=box.elements.file.files[0]
    const wait=main.querySelector('[data-wait]')
    wait.textContent='Restoring. This can take a few minutes. Keep this page open.'
    try{restored(await upload(file,key.trim()))}
    finally{wait.textContent=''}
  })
}
async function upload(file,key){
  let answer
  try{answer=await fetch('/api/door/restore',{method:'POST',headers:{'X-Mercury':'local','X-Owner-Code':code,'X-Backup-Key':key},body:file})}
  catch{throw new Error('The server cannot be reached. Check your connection and try again.')}
  const said=await answer.json().catch(()=>({}))
  if(!answer.ok)throw new Error(said.detail||'That did not work. Try again.')
  return said
}
function restored({counts,deleted,missing=[],olderPasswords}){
  code=''
  const n=(number,one,many)=>`<li>${Number(number)} ${number===1?one:many}</li>`
  show(`<h1>Your backup is back</h1>
    <ul>${n(counts.people,'person','people')}${n(counts.notes,'note','notes')}${n(counts.chats,'chat','chats')}${n(counts.files,'file','files')}</ul>
    ${deleted?'<p>What was deleted after this backup was made stays deleted.</p>':''}
    <p>The backup key you used is the backup key of this server.</p>
    <p>Schedules rest until the owner presses “Start the schedules” under This server.</p>
    <p>Public pages and web addresses for schedules do not come back. Make them again, and also keys for AI tools, invite links and codes.</p>
    ${missing.length?`<p>Not brought back:</p><ul>${missing.map(line=>`<li>${h(line)}</li>`).join('')}</ul>`:''}
    <p>${olderPasswords?'The server is starting again. Sign in with your password as it was on the day of the backup. A password changed or taken back since then works again, so change it under Settings, Devices, or send that person a new link from This server.'
      :'The server is starting again. Sign in with your own password.'}</p>
    <p><a href="/sign-in">Sign in</a></p>`)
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
