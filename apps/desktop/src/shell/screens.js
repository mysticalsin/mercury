// The displays of this Mac, for the settings that choose one.
import * as mac from '../native.ts'
import {s,afterDraw,draw} from './state.js'
import {h,choices} from './ui.js'

let names=[],asked=false
const shown=()=>s.page==='settings'&&['notch','dock'].includes(s.id)
afterDraw(async()=>{
  if(!shown()){asked=false;return}
  if(asked||!mac.can('displays'))return
  asked=true
  const list=await mac.displays()
  if(list===mac.unavailable||!list)return
  const next=list.map(display=>display.name)
  if(next.join()===names.join())return
  names=next
  draw()
})
export function displayChoice(key,label,first){
  const chosen=s.ws.personal[key]||''
  const options=[...first,...names.map(name=>[name,name])]
  // A display that is unplugged stays chosen, and comes back when it does.
  if(chosen&&!options.some(([value])=>value===chosen))options.push([chosen,chosen+' (not connected)'])
  return `<select data-preference="personal|${key}" aria-label="${h(label)}" data-focus="pref-${key}">${choices(options,chosen)}</select>`
}
