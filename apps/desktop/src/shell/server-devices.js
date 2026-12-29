// Settings, Devices on a server: where this account is signed in, a new password, another device.
import {api} from './api.js'
import {s,afterDraw,draw} from './state.js'
import {$,button,clock,confirmAction,date,dialog,field,footer,h,on,toast} from './ui.js'
import {block,setting,open} from './settings-ui.js'
import {onServer,signedInAs} from '../place.ts'
import {copyField,until} from './server-link.js'
import {wrongLine} from './server-wrong.js'

const here=()=>onServer()&&s.ws&&s.page==='settings'&&s.id==='devices'&&!s.closed
const when=stamp=>date(stamp)+' at '+clock(stamp)

async function load(redraw=true){
  if(!here()||s.filters.devices?.loading)return
  const pending=s.filters.devices={loading:true,items:s.filters.devices?.items,wrong:s.filters.devices?.wrong}
  if(redraw)draw()
  try{[pending.items,pending.wrong]=await Promise.all([api('door/devices'),api('door/wrong')])}
  catch(error){pending.error=error.message}
  pending.loading=false
  if(s.filters.devices===pending&&here())draw()
}
afterDraw(()=>{
  if(!here())delete s.filters.devices
  else if(!s.filters.devices)load(false)
})

export function serverDevices(){
  const {items=[],wrong=[],loading,error}=s.filters.devices||{}
  const rows=items.map(d=>setting(d.name+(d.here?' (this one)':''),
    'Signed in '+when(d.since)+' · last used '+when(d.used)+(d.copies?' · copies the backups by itself':''),
    (d.copies?button('Stop copies','stop-copies',String(d.id),'quiet',`aria-label="Stop copies to ${h(d.name)}"`):'')+
    (d.here?open('Sign out','end-here'):button('Sign out','end-device',String(d.id),'quiet',`aria-label="Sign out ${h(d.name)}"`)))).join('')
  return block('Signed in on',rows+(error?`<p role="alert" class="danger">${h(error)}</p>`:''),
    onServer().name,(items.some(d=>!d.here)?button('Sign out everywhere else','end-others','','quiet danger'):'')+button(loading?'Checking…':error?'Retry':'Refresh','check-devices','','quiet',loading?'disabled':''))+
    (wrong.length?block('Wrong passwords',wrong.slice(0,12).map(line=>setting(wrongLine(line),'')).join(''),'','','',
      'Typed for your account, by the hour. If it was not you, make sure your password is long and used nowhere else.'):'')+
    block('This account',
      setting('Another device','Get a code that signs in a phone or another computer as you, or connects Mercury on a Mac.',open('Get a code','device-code'))+
      setting('Password','A new password signs out every other device and ends links and codes made for you.',open('Change password','new-password')))
}
on('check-devices',()=>load())
on('end-device',key=>{
  const device=s.filters.devices?.items?.find(d=>String(d.id)===key)
  if(!device)return load()
  confirmAction('Sign out '+device.name+'?','It loses access at once. Your work stays on the server.','Sign out',async()=>{
    await api('door/devices/'+encodeURIComponent(key)+'/end',{})
    toast('Signed out '+device.name)
    await load()
  })
})
on('end-others',()=>{
  const others=s.filters.devices?.items?.filter(d=>!d.here)||[]
  confirmAction('Sign out everywhere else?','Every other device loses access at once. This one stays signed in. Your password and keys for AI tools keep working: after a lost laptop, change the password here and end the keys as well.','Sign out',async()=>{
    for(const d of others)await api('door/devices/'+encodeURIComponent(d.id)+'/end',{})
    toast('Signed out everywhere else')
    await load()
  })
})
on('stop-copies',async key=>{
  await api('door/devices/'+encodeURIComponent(key)+'/stop-copies',{})
  toast('That device no longer copies the backups')
  await load()
})
on('new-password',()=>{
  dialog('Change password',`<p class="dialog-hint">Every other device is signed out. This one stays signed in. Keys for AI tools keep working.</p>
    <input class="sr" name="username" autocomplete="username" value="${h(signedInAs())}" readonly tabindex="-1" aria-hidden="true">
    ${field('password','New password','','type="password" required minlength="12" maxlength="200" autocomplete="new-password" autofocus')}
    <small>At least 12 characters.</small>
    ${footer('Change password')}`,{
    submit:async({password})=>{
      await api('door/password',{password})
      dialog('Password changed',`<p class="dialog-hint">Your other devices are signed out. Keys for AI tools keep working: if somebody else may have had your password, end them as well.</p>
        <div class="form-end">${button('Close','dismiss','','quiet')}${open('Manage AI tools','go','mind/connections/mcp')}</div>`,{form:false})
      await load()
    }
  })
})
on('device-code',async()=>{
  const {code,until:end}=await api('door/device-code',{})
  dialog('Sign in another device',`<p class="dialog-hint">On the other device, open ${h(location.origin)}/sign-in, choose to use a code and type this one. In Mercury on a Mac, choose Connect to a company in the list of workspaces instead, with the address ${h(location.origin)} and this code. It works once, until ${h(until(end))}.</p>
    <label class="field">Code<input readonly value="${h(code)}" data-code></label>
    <div class="form-end">${button('Close','dismiss','','quiet')}${button('Copy','copy-code','','primary')}</div>`,{form:false,width:460})
})
on('copy-code',()=>copyField($('#dialog [data-code]')))
