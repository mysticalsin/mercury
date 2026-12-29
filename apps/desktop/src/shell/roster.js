import {s,all,get,agents,mine,lead,needsAction} from './state.js'

// Until there's a conversation, keep the order of creation. A room picker
// shows everyone, while keyboard positions follow the current sidebar filter.
export function byActivity(){
  const latest=new Map()
  for(const job of all('job'))latest.set(job.agent,Math.max(latest.get(job.agent)||0,job.updated))
  return agents().sort((a,b)=>Number(b.lead)-Number(a.lead)||(latest.get(b.id)||0)-(latest.get(a.id)||0))
}
export const asking=a=>all('job').find(j=>j.agent===a.id&&needsAction(j))
/** Whoever waits for the person comes first. */
export const waitingFirst=list=>{
  const waits=new Set(list.filter(asking))
  return list.sort((a,b)=>Number(waits.has(b))-Number(waits.has(a)))
}
/** A team's agent is listed under its team until the person writes to it directly. */
const teamRoom=a=>{
  const room=a.team&&get(a.team)
  return room?.agents.includes(a.id)?room:null
}
export function teamOf(a){
  const room=teamRoom(a)
  if(!room)return null
  const direct=all('job').some(j=>j.agent===a.id&&!j.room&&!j.schedule&&!j.delegatedBy&&!j.parentJob&&mine(j))
  return direct?null:room
}
export const underTeam=room=>waitingFirst(byActivity().filter(a=>teamOf(a)?.id===room.id))
export const shows=[['list','One list'],['team','By team'],['kind','By kind of work']]
/** The heading an agent goes under when the list is grouped. */
export function heading(a){
  if(s.filters.show==='team')return teamRoom(a)?.name||'No team'
  if(s.filters.show==='kind')return s.catalog.agents.find(t=>t.name===a.template)?.group||'Other work'
  return ''
}
export function visibleAgents(){
  const grouped=s.filters.show==='team'||s.filters.show==='kind'
  let list=byActivity().filter(a=>!a.lead&&(s.filters.show==='team'||!teamOf(a)))
  if(s.filters.agents==='Mine')list=list.filter(mine)
  if(s.filters.agents==='Workspace')list=list.filter(a=>a.scope==='workspace')
  if(s.filters.agents==='A–Z')list.sort((a,b)=>a.name.localeCompare(b.name))
  waitingFirst(list)
  if(grouped){
    // Kept together, so keyboard positions match what is on screen.
    const order=[...new Set(list.map(heading))]
    list.sort((a,b)=>order.indexOf(heading(a))-order.indexOf(heading(b)))
  }
  return list
}
export function atPosition(position){
  return position===1 ? lead() : visibleAgents()[position-2]
}
