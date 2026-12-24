// Removing a person starts with a card: what they share, who takes it over, and what happens to the rest.
import {s,action,who} from './state.js'
import {$,dialog,footer,h,on,select,toast} from './ui.js'
import {onServer} from '../place.ts'

const lines=[['rooms','Rooms they own'],['agents','Shared agents'],['pages','Pages'],['schedules','Schedules'],['files','Files'],['other','Other shared records'],
  ['theirs','In other people’s rooms, staying with each room’s owner']]

function line([key,label],shared){
  const {count,names}=shared[key]
  if(!count)return ''
  const rest=count-names.length
  const detail=key==='other'?String(count):
    [...names.map(h),rest?(names.length?rest+' more':String(rest))+' you can’t open':''].filter(Boolean).join(', ')
  return `<li><b>${label}:</b> ${detail}</li>`
}
on('remove-person',async address=>{
  const wid=s.ws.id
  const review=await action('people.shared',{address},{reload:false})
  if(s.ws?.id!==wid)return
  const name=who(address)
  const held=lines.map(entry=>line(entry,review.shared)).join('')
  const form=dialog('Remove '+name+'?',`
    ${held?`<p>${h(name)} shares these:</p><ul class="handover-list">${held}</ul>`:`<p>${h(name)} shares nothing in this workspace.</p>`}
    ${select('takeover','Taken over by',review.takers.map(a=>[a,a===s.ws.actor?who(a)+' (you)':who(a)]),review.takers[0])}
    <p class="dialog-hint">Their access and running work end now. Shared things move to the person above and rooms keep working, except what sits in another person’s room. Their schedules arrive paused. Earlier versions from before something was shared are deleted.</p>
    <p class="dialog-hint">What was private to them stays closed for 30 days, and nobody else can read it. Invite them again in that time and it comes back when they accept. After that it is deleted. ${onServer()?'The notes, meetings and tasks in their own folder stay on the server, and older backups can still hold what was deleted.':'Older backups on this Mac can still hold it.'}</p>
    ${footer('Remove')}`,{
      width:500,
      submit:async({takeover})=>{
        await action('people.remove',{address,takeover})
        toast(name+' was removed.')
      }
    })
  $('[type=submit]',form).classList.add('destructive')
})
