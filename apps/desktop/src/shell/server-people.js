// Settings, This server: the owner's page with everybody who has an account on it.
import {api} from './api.js'
import {s,afterDraw,draw} from './state.js'
import {button,confirmAction,h,on,toast} from './ui.js'
import {block,setting,muted} from './settings-ui.js'
import {onServer} from '../place.ts'
import {newLink} from './server-link.js'
import {wrongSummary} from './server-wrong.js'

const here=()=>!!onServer()?.owner&&s.ws&&s.page==='settings'&&s.id==='server'

async function load(redraw=true){
  if(!here()||s.filters.people?.loading)return
  const pending=s.filters.people={loading:true,items:s.filters.people?.items}
  if(redraw)draw()
  try{pending.items=await api('door/people')}
  catch(error){pending.error=error.message}
  pending.loading=false
  if(s.filters.people===pending&&here())draw()
}
afterDraw(()=>{
  if(!here())delete s.filters.people
  else if(!s.filters.people)load(false)
})

const state=p=>[p.address,p.owner?'Owner':'',p.disabled?'Switched off':!p.joined?'No password yet, send a new link':
  p.sessions===1?'Signed in on 1 device':p.sessions?'Signed in on '+p.sessions+' devices':'Not signed in',
  wrongSummary(p.wrong)].filter(Boolean).join(' · ')
function controls(p){
  if(p.owner)return `<div class="flex wrap">${muted('You')}${button('Sign out everywhere','own-out',p.address,'quiet',`aria-label="Sign out everywhere else"`)}</div>`
  const who=h(p.address)
  if(p.disabled)return button('Switch on','person-on',p.address,'quiet',`aria-label="Switch on ${who}"`)
  return `<div class="flex wrap">${button('New link','new-link',p.address,'quiet',`aria-label="New link for ${who}"`)}
    ${p.sessions?button('Sign out everywhere','person-out',p.address,'quiet',`aria-label="Sign out ${who}"`):''}
    ${button('Switch off','person-off',p.address,'quiet danger',`aria-label="Switch off ${who}"`)}</div>`
}
export function serverPeople(){
  const {items=[],loading,error}=s.filters.people||{}
  const rows=items.map(p=>setting(p.name||p.address,state(p),controls(p))).join('')
  return block('People',rows+(error?`<p role="alert" class="danger">${h(error)}</p>`:''),'',
    button(loading?'Checking…':error?'Retry':'Refresh','check-people','','quiet',loading?'disabled':''),'',
    'Everybody with an account on this server. Invite new people in Settings, Workspace. If you lose your own password, run local-brain admin link on the server’s console.')
}
async function change(what,address,done){
  await api('door/people/'+what,{address})
  toast(done)
  delete s.filters.restored
  await load()
  draw()
}
on('check-people',()=>load())
on('person-on',address=>change('on',address,'Switched on'))
on('person-out',address=>confirmAction('Sign out '+address+' everywhere?','Their devices, their keys for AI tools and their password all stop working, for a lost laptop. They cannot sign in again until you send them a new link, which is made next.','Sign out everywhere',
  async()=>{
    await change('sign-out',address,'Signed out everywhere')
    await newLink(address)
  }))
on('own-out',address=>confirmAction('Sign out your other devices?','Every other device of yours is signed out and all your keys for AI tools end, and so do links and codes made for you. This window stays signed in and your password stays the same.','Sign out',
  ()=>change('sign-out',address,'Your other devices are signed out')))
on('person-off',address=>confirmAction('Switch off '+address+'?','They are signed out, their runs and schedules stop and their connected apps are disconnected. Their private chats, agents and other items in workspaces are deleted after 30 days, unless you switch them on again first. The notes, meetings and tasks in their own folder stay on the server.','Switch off',
  ()=>change('off',address,'Switched off'),true))
