// A copy of an agent to hand to someone else. Before it is made, a list shows what looks private and
// where. A key blocks the copy until it is taken out of the agent.
import {s,all,get} from './state.js'
import {api,download} from './api.js'
import {shareable,hasSensitive} from './import-reader.js'
import {button,dialog,footer,h,on} from './ui.js'

const found={
  'key':/\b(?:sk|pk|rk)-[\w-]{16,}|\bgh[pousr]_\w{20,}|\bxox[abprs]-[\w-]{10,}|\bAKIA[0-9A-Z]{16}\b|\beyJ[\w-]{10,}\.[\w-]{10,}\.[\w-]{10,}|-----BEGIN [\w ]*PRIVATE KEY-----|\bbearer\s+[\w.-]{8,}|(?<![a-z0-9])(?:api[-_ ]?key|access[-_ ]?token|password|passphrase|client[-_ ]?secret|secret|token|credential)s?(?:[-_](?:key|token|id))?["']?\s*[:=]\s*\S+|https?:\/\/[^\s/]+@/gi,
  'mail address':/[\w.+-]+@[\w-]+(?:\.[\w-]+)+/g,
  'link':/\b(?:https?:\/\/|www\.)[^\s<>"')]+/gi,
  'phone number':/(?<![\w.-])(?:\+\d[\d ().-]{6,}\d|\(\d{3}\)[ .-]?\d{3}[ .-]?\d{4}|\d{3}[ .-]\d{3}[ .-]\d{4}|0\d(?:[ .-]?\d{2}){4})(?![\w-])/g
}
/** Every text in the copy with the field it is in. */
function texts(value,where=''){
  if(typeof value==='string')return [[value,where]]
  if(Array.isArray(value))return value.flatMap((item,i)=>texts(item,where+' '+(item?.name||i+1)))
  if(!value||typeof value!=='object')return []
  return Object.entries(value).flatMap(([key,item])=>key==='madeBy'?[]:texts(item,where?where+', '+key:key))
}
/** Each thing in the copy that looks private: what kind, the words and the field they are in. */
export function privacy(spec,members=[]){
  const list=[]
  for(const [text,where] of texts(spec)){
    for(const [kind,pattern] of Object.entries(found))
      for(const [match] of text.matchAll(pattern))list.push({kind,match,where})
    // A line the import would take out as sensitive does not leave either.
    for(const line of text.split('\n'))
      if(hasSensitive(line)&&!list.some(item=>item.kind==='key'&&item.where===where&&line.includes(item.match)))
        list.push({kind:'key',match:line.trim(),where})
    for(const name of members)if(name.length>2&&text.toLowerCase().includes(name.toLowerCase()))
      list.push({kind:'name of a member',match:name,where})
  }
  return list
}
// Mercury's own check for keys knows more shapes than the list above. It runs on this Mac and
// takes each text as it is, so an escaped line break cannot hide the start of a key.
async function knownKeys(spec){
  const answers=await Promise.all(texts(spec).filter(([text])=>text.trim()).map(async([content,where])=>{
    const {firewall}=await api('firewall/preview',{title:'',content})
    return firewall.redactedSecrets.map(kind=>({kind:'key',match:'',label:kind.replaceAll('_',' '),where}))
  }))
  return answers.flat()
}
const planned=['name','prompt','frequency','at','zone','days','monthDay','interval','endHour']
async function appsOf(a){
  const apps=new Set(a.needs||[])
  const {connections=[]}=await api('connections')
  for(const c of connections.filter(c=>c.app&&c.agents)){
    const page=await api('connections/'+c.id)
    if(page.agents?.includes(a.id))apps.add(c.app)
  }
  return [...apps].sort()
}
export async function copyOf(a){
  const skills=a.skills.map(key=>{
    const saved=get(key)
    const note=s.catalog.skillNotes?.[key]
    return saved?{name:saved.name,instructions:saved.instructions,when:saved.when||'',tools:saved.tools||[]}:
      {name:key,instructions:s.catalog.skills[key],when:note?.when||'',tools:note?.tools||[]}
  }).filter(skill=>skill.instructions)
  const schedules=all('schedule').filter(plan=>plan.agent===a.id)
    .map(plan=>Object.fromEntries(planned.filter(key=>plan[key]!==undefined).map(key=>[key,plan[key]])))
  const maker=s.ws.members.find(m=>m.address===s.ws.actor)?.name||'A Mercury user'
  return {...Object.fromEntries(['name','face','title','purpose','instructions','rules'].map(key=>[key,a[key]||''])),
    madeBy:maker,tools:a.tools.filter(t=>shareable.includes(t)),apps:await appsOf(a),skills,schedules}
}
on('agent-share',async id=>{
  const a=get(id)
  const spec=await copyOf(a)
  const list=privacy(spec,s.ws.members.map(m=>m.name))
  list.push(...(await knownKeys(spec)).filter(key=>!list.some(item=>item.kind==='key'&&item.where===key.where)))
  const blocked=list.some(item=>item.kind==='key')
  const content=JSON.stringify(spec,null,2)
  const short=item=>item.kind==='key'?item.label||item.match.slice(0,6)+'…':item.match.slice(0,80)
  dialog('Share a copy',`<p class="dialog-hint">The copy holds its instructions, its skills, the tools and apps it works with, its schedules (paused when it arrives) and your name. Chats, files, memory and connections stay here.</p>
    ${list.length?`<div class="stack"><strong>Looks private</strong>
      ${list.map(item=>`<small>${h(item.kind)}: ${h(short(item))} · in ${h(item.where)}</small>`).join('')}</div>`:
      '<p>No names of members, addresses, numbers, links or keys were recognised. Read it anyway.</p>'}
    ${blocked?`<p role="alert" class="danger">It holds what looks like a key, a password or a sign-in line. Take it out of the agent, then share again.</p>`:''}
    <pre>${h(content)}</pre>
    ${blocked?`<div class="flex end">${button('Close','dismiss','','quiet')}${button('Edit agent','agent-edit',a.id,'btn')}</div>`:footer('Download copy')}`,
    {width:540,...(blocked?{form:false}:{submit:()=>download('agent.json',content,'application/json')})})
})
