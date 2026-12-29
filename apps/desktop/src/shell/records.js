import {mayManage} from './brain-data.js'
import {s,all,get,agents,action,path,who} from './state.js'
import {api} from './api.js'
import {$,on,fire,h,button,dialog,dismiss,date,clock,rev,empty,select,confirmAction,toast} from './ui.js'
import {changes} from './line-diff.js'

export function audience(item={}) {
  const scope=item.room || item.scope || 'private'
  const rooms=all('room').filter(r=>!r.archived).map(r=>[r.id,r.name])
  return `<div class="field-row audience">
    ${select('audience','Who can see this?',[['private','Just me'],['workspace','Everyone in the workspace'],...rooms],scope)}
    ${select('agent','Limit to one agent',[['','No limit'],...agents().map(a=>[a.id,a.name])],item.agent)}
  </div>`
}
export function wireAudience(box) {
  const list=$('[name=audience]',box),agent=$('[name=agent]',box)
  if (!agent || !list) return
  list.onchange=()=>{
    const room=get(list.value)
    for(const opt of agent.options){
      const a=get(opt.value)
      opt.disabled=!!a && (room?!room.agents.includes(opt.value):list.value==='workspace' && a.scope!=='workspace')
    }
    if (agent.selectedOptions[0]?.disabled) agent.value=''
  }
  list.onchange()
}
export function readAudience({audience='private',agent=''}) {
  const room=get(audience)?.kind==='room'?audience:''
  return {agent,room,scope:room?'room':audience}
}
export const scopeLabel=item=>item.room?get(item.room)?.name||'Room':item.scope==='workspace'?'Everyone in the workspace':item.sharedTeam?'Team: '+(get(item.sharedTeam)?.name||'a team'):'Just me'

// Fill only the dialog that began a read. A dismissal or a workspace switch invalidates it.
export async function readRecord(key, show, endpoint='item') {
  const box=dialog('Opening…','<div role="status" class="muted">Loading…</div>',{form:false})
  const wid=s.ws.id
  try {
    const data=await api(path()+'/'+endpoint+'/'+encodeURIComponent(key))
    if (box.isConnected && wid===s.ws?.id) return show(data)
  } catch(err){
    if (box.isConnected) throw err
  }
}
const writer=actor=>actor?get(actor)?.name||who(actor):''
function versionSummary(item,values) {
  if(item.kind==='agent') return [values.title,values.purpose,values.instructions,values.rules,values.model,values.permission].filter(Boolean).join('\n\n')
  return values.text || values.instructions || values.original || values.type || ''
}
on('history',key=>readRecord(key,async history=>{
  const item=get(key),wid=s.ws.id,box=$('#dialog')
  const current=history.length?await api(path()+'/item/'+encodeURIComponent(key)):null
  if(!box.open||wid!==s.ws?.id)return
  const body=history.map(row=>{
    const v=row.values
    // A version kept before Mercury noted its writer says nothing about who or when.
    const written=[row.saved&&date(row.saved),row.saved&&clock(row.saved),h(writer(row.actor))].filter(Boolean).join(' · ')
    return `<details class="revision"><summary>${h(v.name||v.title)} · v${row.version}${written?`<small>${written}</small>`:''}</summary>
      ${changes(versionSummary(item,v),versionSummary(item,current))}
      ${item.kind==='source'||item.folderCopy||item.kind==='knowledge'&&!mayManage(item)?'':button('Restore this version','restore-version',[key,item.version,row.version].join('|'),'btn')}</details>`
  }).join('')
  dialog('Earlier versions',body||empty('History','No earlier versions','Changes are saved here when you edit this item.'),{form:false,width:630})
},'history'))
on('restore-version',value=>{
  const [id,version,revision]=value.split('|')
  const item=get(id)
  confirmAction('Restore this version?',item.inferred?'This will require another review before use.':item.kind==='artifact'&&item.scope==='workspace'?'Everyone in the workspace will see this version. The current one stays in history.':'Your current version will remain in history.','Restore',async()=>{
    await action('restore',{id,version:+version,revision:+revision})
    dismiss()
    toast('Version restored')
    if(item.kind==='artifact'&&(s.page!=='pages'||s.id!==id)) await fire('preview',id)
    if(item.kind==='knowledge') await fire('knowledge',id)
  })
})
