// How far one agent may go on one connection. The connection's page and the agent's pages all show
// and change this same value. Until the person sets one here, it starts from what was chosen when
// the agent was hired or edited.
import {api} from './api.js'
import {s,get} from './state.js'
import {h,select,toast} from './ui.js'

export const levelNames=[['','Not allowed'],['read','Read'],['change','Create and change'],['send','Send'],
  ['ask','Everything, asking before each change'],['all','Everything']]
export const levelName=level=>levelNames.find(([key])=>key===level)?.[1]||''
export const atHiring=(c,agent)=>(agent.apps||[]).find(use=>use.name===(c.app||c.name))?.access||''

/** The same rule as the server applies before it offers or runs a tool. */
export function levelOf(c,agent){
  if(!c.who?.includes(agent.id))return ''
  if(c.levels?.[agent.id])return c.levels[agent.id]
  const chosen=atHiring(c,agent)
  if(chosen==='none'||(chosen==='read'&&c.kind!=='app'))return ''
  return chosen==='read'||chosen==='ask'?chosen:'all'
}
export const levelSelect=(c,agent,label)=>
  select('level:'+c.id+':'+agent.id,label,levelNames,levelOf(c,agent),`data-level="${h(c.id+'|'+agent.id)}"`)
export function levelBody(key,level){
  const agent=key.split('|')[1]
  return {workspace:s.ws.id,agent,...(level?{level}:{allowed:false})}
}
const title=c=>c.name+(c.accounts>1&&c.account?' ('+c.account+')':'')
const listed=async()=>(await api('connections').catch(()=>null))?.connections||[]

/** Every connection, as it stands for one agent. Shown on the agent's page. */
export async function agentConnections(root,agent){
  const found=await listed()
  if(!found.length||!root?.isConnected)return
  root.innerHTML='<small>How far it may go in your connections</small>'+
    found.map(c=>levelSelect(c,agent,title(c))).join('')
}

/** Where an agent is already on a connection, its editor changes that value and no other. */
export async function editLevels(form,agent){
  const found=await listed()
  if(!form?.isConnected)return
  for(const row of form.querySelectorAll('[data-app]')){
    const name=row.dataset.app
    const held=found.filter(c=>(c.app||c.name)===name&&c.who?.includes(agent.id))
    if(!held.length)continue
    const chosen=row.querySelector('select')?.value||'read'
    row.innerHTML=`<input type="hidden" name="${h('access:'+name)}" value="${h(chosen)}">`+
      held.map(c=>levelSelect(c,agent,title(c))).join('')
  }
}

// The connection's own page redraws itself, so it listens for itself.
document.addEventListener('change',async event=>{
  const el=event.target, key=el.dataset?.level
  if(!key||el.closest('[data-connection]'))return
  el.disabled=true
  try{
    await api(`connections/${key.split('|')[0]}/agents`,levelBody(key,el.value))
    const agent=get(key.split('|')[1])
    toast((agent?.name||'The agent')+': '+levelName(el.value))
  }catch(error){toast(error.message)}
  el.disabled=false
})
