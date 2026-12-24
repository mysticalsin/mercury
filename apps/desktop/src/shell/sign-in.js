// Signing in: with the password, or with a short code from a device that is already signed in.
import {door,followLook,deviceName,enter,h,field,show,send,failure} from './door.js'

followLook()
let name='Mercury',owned=true
function password(){
  const main=show(`<h1>Sign in to ${h(name)}</h1>
    ${owned?'':'<p role="status">Nobody has joined this server yet. Open the one-time link from the server’s log.</p>'}
    <form>${failure}
      ${field('Email address','address','type="email" required maxlength="200" autocomplete="username" autofocus')}
      ${field('Password','password','type="password" required maxlength="200" autocomplete="current-password"')}
      <button type="submit" class="primary">Sign in</button>
    </form>
    <button type="button" class="quiet" data-code>Use a code from another device</button>
    <p><small>Lost your password? Ask whoever invited you for a new link. The owner of the server makes one on its console with local-brain admin link.</small></p>`)
  send(main.querySelector('form'),async values=>{
    await door('door/sign-in',{...values,device:deviceName()})
    enter()
  })
  main.querySelector('[data-code]').onclick=code
}
function code(){
  const main=show(`<h1>Sign in with a code</h1>
    <p>On a device where you are signed in, open Settings, Devices and choose Get a code.</p>
    <form>${failure}
      ${field('Code','code','required maxlength="40" autocomplete="one-time-code" autocapitalize="characters" spellcheck="false" autofocus')}
      <button type="submit" class="primary">Sign in</button>
    </form>
    <button type="button" class="quiet" data-password>Use your password instead</button>`)
  send(main.querySelector('form'),async values=>{
    await door('door/device',{code:values.code.trim(),device:deviceName()})
    enter()
  })
  main.querySelector('[data-password]').onclick=password
}

// The server's name is a nicety: the form works without it.
door('server').then(said=>{name=said.name||name;owned=said.owned!==false},()=>{}).then(password)
