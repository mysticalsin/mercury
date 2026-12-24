// Which agent, outside tool or key has read a Brain item, and when.
import {api} from './api.js'
import {here} from '../place.ts'
import {h,date,clock} from './ui.js'

export async function showReaders(id){
  let told
  // A server without this route leaves the list out: nothing is claimed about it.
  try{told=await api('items/'+encodeURIComponent(id)+'/readers')}catch{return}
  const place=document.querySelector('#dialog [data-readers]')
  if(!told?.since||place?.dataset.readers!==id)return
  const line=read=>`<li>${h(read.reader)}, ${read.via==='tool'?'outside tool or key':'agent'}, ${date(read.at)} ${clock(read.at)}</li>`
  place.innerHTML=`<h3>Read by</h3>
    ${told.readers.length?`<ul>${told.readers.map(line).join('')}</ul>`:'<p class="muted">No agent, outside tool or key of yours has read it.</p>'}
    <p class="muted">This list is kept on ${here()} since ${date(told.since)}. Your own reading is not in it.</p>`
}
