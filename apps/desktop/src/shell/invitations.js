// Invitations for the person signed in here: accept, decline, or not now, which asks again at the next start.
import {api} from './api.js'
import {s,afterDraw,switchWorkspace} from './state.js'
import {onServer} from './server-line.js'
import {button,date,dialog,empty,fire,guard,h,on} from './ui.js'

function card(i){
  const inviter=h(i.inviter)
  const when=i.expired?`This invitation expired on ${h(date(i.expires))}. Ask ${inviter} for a new one.`:
    i.expires?`Open until ${h(date(i.expires))}.`:''
  return `<div class="card stack"><div><h3>${h(i.name)}</h3><small>${inviter} · ${h(i.role)}</small>
    <p class="dialog-hint">${when}</p></div>
    <div class="flex end">${button('Decline','respond-invite','no|'+i.id,'quiet')}${i.expired?'':
      button('Not now','dismiss','','quiet')+button('Join workspace','respond-invite','yes|'+i.id,'primary')}</div></div>`
}
on('invites',async ()=>{
  const {invitations,user}=await api('session')
  dialog('Invitations',invitations.map(card).join('')||
    empty('Mail','No invitations','An invitation shows here only when you are signed in with the address it was sent to. You are signed in as '+(user?.address||s.session.user.address)+'.'),{form:false})
})
on('respond-invite',async key=>{
  const [answer,id]=key.split('|')
  await api('invitations/'+id,{accept:answer==='yes'})
  if(answer==='yes') await switchWorkspace(id)
  else await fire('invites')
})
// Once for each start of the window.
let asked=false
afterDraw(()=>{
  if(asked||s.busy||!s.session||!onServer()||window.mercuryCompanion)return
  asked=true
  if(s.session.invitations.some(i=>i.expired===false))guard(fire)('invites')
})
