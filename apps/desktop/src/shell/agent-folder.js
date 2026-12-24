// What an agent saved in its own folder on this Mac, beside its other files.
import * as mac from '../native.ts'
import {s,path,draw} from './state.js'
import {api} from './api.js'
import {h,button,relative} from './ui.js'
import {icon} from './icons.js'

const seen=new Map()
const kinds={Documents:/\.(pdf|docx?|xlsx?|pptx?|pages|rtf|odt)$/i,Images:/\.(png|jpe?g|gif|webp|svg)$/i,
  Audio:/\.(mp3|m4a|wav|ogg|flac|aac)$/i,Video:/\.(mp4|m4v|webm|mov|ogv)$/i}
const kind=name=>Object.keys(kinds).find(k=>kinds[k].test(name))||'Text and code'

function read(agent){
  const held=seen.get(agent)
  if(held&&Date.now()-held.at<5000)return held
  const next={at:Date.now(),files:held?.files||[],more:held?.more,error:''}
  seen.set(agent,next)
  api(path()+'/action/agent.folder',{agent}).then(
    found=>Object.assign(next,found),
    error=>{next.error=error.message}
  ).then(()=>{if(s.rail==='Files')draw()})
  return next
}
/** The files of the agent's own folder, in the shape the Files panel filters. */
export function folderFiles(agent){
  return read(agent).files.map(f=>({...f,type:kind(f.name),local:true}))
}
export function folderRow(f){
  const show=mac.can('reveal')?button('Show in Finder','reveal',f.path,'link'):''
  return `<div class="line">${icon('File')}<span class="fill"><b class="clip">${h(f.name)}</b><small>In its own folder · ${relative(f.updated)}</small></span>${show}</div>`
}
export function folderNote(agent){
  const held=read(agent)
  return (held.error?`<p class="muted small-copy">${h(held.error)}</p>`:'')+
    (held.more?'<p class="muted small-copy">Only the first 200 files of its folder are listed.</p>':'')
}
