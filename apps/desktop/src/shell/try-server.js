// Settings, Workspace, "Try a server on this Mac": Mercury's own program as a server on this computer
// only, so that two people in two browsers can be tried before a real one is set up.
import {can,openLink,tryServer,unavailable} from '../native.ts'
import {s,afterDraw,draw} from './state.js'
import {$,button,guard,h,on} from './ui.js'
import {block,setting,open} from './settings-ui.js'
import {copyField} from './server-link.js'

let running=null,busy='',problem=''
const here=()=>s.ws&&s.page==='settings'&&s.id==='workspace'&&can('tryServer')
let seen=false
afterDraw(guard(async()=>{
  const now=!!here()&&!seen
  seen=!!here()
  if(!now||busy)return
  await look()
}))
/** What listens now. The first owner's link is gone from it once somebody has joined. */
async function look(){
  const found=await tryServer()
  if(found!==unavailable){running=found;draw()}
}
// The person joins in the browser and comes back to this window.
window.addEventListener('focus',guard(async()=>{
  if(here()&&!busy&&running?.link)await look()
}))

async function change(start){
  if(busy)return
  busy=start?'Starting…':'Stopping…'
  problem=''
  draw()
  try{running=await tryServer(start)}
  catch(error){
    problem=String(error?.message||error)
    running=null
  }
  busy=''
  draw()
}
export function tryServerSetting(){
  if(!can('tryServer'))return ''
  const toggle=button(busy||(running?'Stop':'Start'),running?'try-stop':'try-start','','btn',busy?'disabled':'')
  const rows=running?
    setting('Address',running.address,open('Open in browser','try-open'))+
    (running.link?`<div class="setting-row"><label class="field fill">One-time link for the first owner<input readonly value="${h(running.link)}" data-try-link></label>
      ${button('Copy','try-copy','','btn')}</div>
      <p class="dialog-hint">It works once. If it no longer works before anybody has joined, stop the server and start it again.</p>`:''):''
  return block('Server',
    setting('Try a server on this Mac',running?'It runs on this Mac only and stops when you quit Mercury. To try two people, use a private window for the second.':
      'Runs Mercury as a server that only this Mac can reach, apart from your own work, to see how a shared one behaves.',toggle)+
    rows+(problem?`<p role="alert" class="danger">${h(problem)}</p>`:''))
}
on('try-start',()=>change(true))
on('try-stop',()=>change(false))
// Asked again first: a link somebody has used opens nothing.
on('try-open',async()=>{
  await look()
  if(running)await openLink(running.link||running.address)
})
on('try-copy',()=>copyField($('[data-try-link]')))
