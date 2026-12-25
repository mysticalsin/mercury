// A team as the audience of one agent, room, Brain item or page. Only its owner chooses it, and the
// server checks every choice again.
import {s,all,get,mine,action,who} from './state.js'
import {h,rev,on,row,menu,button,confirmAction} from './ui.js'
import {icon} from './icons.js'

/** The teams this person may choose: the ones they are in, or any for an administrator. */
const offeredTeams=()=>all('group').filter(g=>s.ws.admin||g.people.includes(s.ws.actor))
export const teamName=item=>item?.sharedTeam?get(item.sharedTeam)?.name||'a team':''

function shareable(item){
  if(!mine(item)) return false
  if(item.kind==='room') return true
  if(item.scope!=='private'||item.room) return false
  if(item.kind==='agent') return !item.lead&&item.permission!=='Just do it'
  if(item.kind==='knowledge') return item.state==='approved'&&item.area!=='People'
  return item.kind==='artifact'&&!item.folderCopy&&!item.folderId
}
/** A colleague's agent whose instructions changed since this person last used it, see `team::present`. */
export const retaughtNote=(agent,read='')=>agent?.retaught?`<p class="dialog-hint" role="status">${h(who(agent.owner))} changed what ${h(agent.name)} is told since you last used it. ${read}</p>`:''
export function teamButton(item,cls='btn'){
  if(!shareable(item)||!item.sharedTeam&&!offeredTeams().length) return ''
  return button(icon('UsersRound',14)+h(item.sharedTeam?'Team: '+teamName(item):'Share with a team'),'team-menu',item.id,cls,'aria-haspopup="menu"')
}
export const teamRows=item=>shareable(item)?offeredTeams().map(g=>
  row('UsersRound','Team: '+g.name,'team-share',item.id+'|'+g.id,g.id===item.sharedTeam?icon('Check'):'')).join(''):''
on('team-menu',(id,el)=>{
  const item=get(id)
  menu(el,row('Lock','Only me','team-share',id+'|',item.sharedTeam?'':icon('Check'))+teamRows(item),{width:275,label:'Which team can see this?'})
})
on('team-share',value=>{
  const [id,team]=value.split('|'),item=get(id)
  if(team===(item.sharedTeam||'')) return
  const after=team?`Everyone in ${get(team).name} can see this. Only you can change it.`+
    (item.kind==='room'?' The people of the room become the people of the team, and pending work stops.':''):
    'The team loses access at once, and its work that relies on this stops.'
  confirmAction('Change access?',after,'Change access',()=>action('team.share',{...rev(item),team}))
})
