// The row in Settings, Privacy that says whether sensitive changes ask for Touch ID or the Mac's password.
import {api} from './api.js'
import {s,afterDraw,draw} from './state.js'
import {button,guard,on} from './ui.js'
import {setting,muted} from './settings-ui.js'
import {onServer} from '../place.ts'

let status=null,opened=false
const here=()=>s.ws&&s.page==='settings'&&s.id==='privacy'
async function load(){
  // A company server asks for the password instead. A copy without this route leaves the row out: nothing is claimed about it.
  if(onServer())return
  try{status=await api('identity')}catch{return}
  if(typeof status?.on!=='boolean')status=null
  if(here())draw()
}
afterDraw(guard(()=>{
  const now=!!here()&&!opened
  opened=!!here()
  if(now)return load()
}))
export function proofSetting(){
  if(!status)return ''
  const {available,on:asks,mayChange}=status
  const label='Ask for Touch ID or your Mac’s password'
  if(!available)return setting(label,'This copy of Mercury can’t show that prompt, because it is not the Mac app or this Mac has no password. You get the usual confirmation cards only.',muted('Not available'))
  const hint='Before deleting a workspace or your account, exporting everything, changing roles, removing people, and replacing or removing a stored key, if the last time was over ten minutes ago.'
  const control=mayChange?button('<i></i>','proof-switch',String(!asks),'switch',
    `role="switch" data-focus="proof-switch" aria-label="${label}" aria-checked="${asks}"`):muted(asks?'On':'Off')
  return setting(label,hint,control)
}
on('proof-switch',async value=>{
  await api('identity',{on:value==='true'})
  await load()
})
