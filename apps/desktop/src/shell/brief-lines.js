// An empty part of the company brief is offered lines from the documents already in the Brain. Each
// names its document and is only saved when the person says yes.
import {s,path,draw,action} from './state.js'
import {api} from './api.js'
import {h,button,on,toast} from './ui.js'
import {ValidationError} from './validation.js'

const held=new Map()
const keyOf=(area,slot)=>[s.ws.id,s.ws.revision,area,slot].join('|')

export function briefLines(area,slot,about){
  const key=keyOf(area,slot)
  let entry=held.get(key)
  if(!entry){
    if(held.size>60)held.clear()
    entry={area,slot,lines:[]}
    held.set(key,entry)
    api(path()+'/action/brain.lines',{area,slot,about}).then(found=>{
      entry.lines=found?.lines||[]
      if(entry.lines.length&&s.page==='brain')draw()
    },()=>{})
  }
  return entry.lines.map((found,at)=>`<div class="vacant-row brief-line">
    <div><p>${h(found.line)}</p><small>From ${h(found.title)}</small></div>
    ${button('Use this line','brief-use',[area,slot,at].join('|'),'btn')}</div>`).join('')
}
on('brief-use',async key=>{
  const [area,slot,at]=key.split('|')
  const found=held.get(keyOf(area,slot))?.lines[+at]
  if(!found)throw new ValidationError('The documents changed. Choose again.')
  const item=await action('brain.brief',{id:found.id,version:found.version,line:found.line,area,slot})
  toast(item.state==='pending'?'Waiting for an owner or admin to review':'Added to the brief')
})
