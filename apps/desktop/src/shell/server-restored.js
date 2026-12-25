// After a restore: what is left to do, for the owner, under This server and on Today. Schedules rest
// until the owner starts them.
import {api} from './api.js'
import {s,afterDraw,draw} from './state.js'
import {button,h,on,toast} from './ui.js'
import {block,setting,muted} from './settings-ui.js'
import {onServer} from '../place.ts'

const here=()=>!!onServer()?.owner&&!!s.ws&&(s.page==='today'||s.page==='settings'&&s.id==='server')

async function load(){
  const pending=s.filters.restored={page:s.page}
  try{
    pending.resting=!!(await api('admin/status')).resting
    if(pending.resting)pending.people=await api('door/people')
  }catch(error){pending.error=error.message}
  if(s.filters.restored===pending&&here())draw()
}
afterDraw(()=>{
  if(!here())delete s.filters.restored
  else if(s.filters.restored?.page!==s.page)load()
})

const who=p=>setting(p.name||p.address,p.address+(p.disabled?' · Switched off':''),p.owner?muted('You'):p.disabled?'':
  button('Switch off','person-off',p.address,'quiet danger',`aria-label="Switch off ${h(p.address)} after the restore"`))

export function serverRestored(){
  const {resting,people=[]}=(here()&&s.filters.restored)||{}
  if(!resting)return ''
  return block('Finish the restore',
    setting('1. Who can sign in','People who left after the backup was made can sign in again. Switch them off.')+people.map(who).join('')+
    setting('2. Make again what did not come back','Keys for AI tools, public pages, web addresses of schedules, invite links and codes.')+
    setting('3. Start the schedules','Until then no schedule and no waiting work starts by itself. On a practice server, leave them resting.',
      button('Start the schedules','start-schedules','','primary')))
}
on('start-schedules',async()=>{
  await api('admin/schedules/start',{})
  s.filters.restored={page:s.page,resting:false}
  toast('The schedules run again')
  draw()
})
