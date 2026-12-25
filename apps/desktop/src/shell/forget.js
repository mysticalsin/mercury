// "Forget about ...": the one place where something is deleted for good. Every place is listed
// first, only what is ticked goes, and what Mercury cannot reach is said.
import {action} from './state.js'
import {$$,on,h,button,dialog,dismiss,field,footer,confirmAction,toast} from './ui.js'

const kinds={note:'Notes',copy:'Copies of connected apps',brain:'Brain',record:'Records',chat:'Chats',meeting:'Meetings',
  task:'Tasks',file:'Files',versions:'Earlier versions',trash:'Trash',other:'Elsewhere in Mercury'}
// What the open list is about, and the joined spellings that were unticked.
let about='',without=[]

export const forgetButton=(name='')=>button('Forget about…','forget-about',name,'quiet')

on('forget-about',name=>dialog('Forget about…',`
  ${field('about','A name or a phrase',name,'required maxlength="200" autofocus')}
  <p class="dialog-hint">Mercury first lists every place that holds it. Nothing is deleted yet.</p>
  ${footer('Show the places')}`,{submit:async values=>show(await action('forget.find',{about:values.about},{reload:false}))}))

const cannot=list=>`<section class="stack"><h3>What Mercury cannot reach</h3><ul>${list.map(line=>`<li>${h(line)}</li>`).join('')}</ul></section>`

function show(found){
  about=found.about
  without=found.without||[]
  const also=found.also?.length?`<fieldset class="stack"><legend>Also looks for, because you joined them</legend>${found.also.map(name=>`<label class="flex">
      <input type="checkbox" data-forget-also value="${h(name)}" ${without.includes(name)?'':'checked'}><span>${h(name)}</span></label>`).join('')}</fieldset>`:''
  const groups=Object.entries(kinds).map(([kind,label])=>{
    const places=found.places.filter(p=>p.kind===kind)
    return places.length?`<fieldset class="stack"><legend>${label}</legend>${places.map(p=>`<label class="flex">
      <input type="checkbox" name="place" value="${h(p.key)}">
      <span class="fill"><strong class="clip">${h(p.title)}</strong><small>${h(p.detail)}</small></span></label>`).join('')}</fieldset>`:''
  }).join('')
  dialog('Forget about '+about,`
    ${also}
    ${groups||'<p>Nothing Mercury can reach holds this.</p>'}
    <p class="dialog-hint">Search is rebuilt from what is left. A salted mark stays, so that a connected source does not bring it back.</p>
    ${cannot(found.cannot)}
    <footer class="form-end">${groups?button('Delete what is ticked','forget-remove','','primary'):''}</footer>`,{form:false,width:600,cls:'forget-list'})
}
document.addEventListener('change',async event=>{
  if(!event.target.matches?.('#dialog[open] [data-forget-also]'))return
  const off=$$('#dialog[open] [data-forget-also]').filter(box=>!box.checked).map(box=>box.value)
  try{show(await action('forget.find',{about,without:off},{reload:false}))}catch(error){toast(error.message,true)}
})
on('forget-remove',()=>{
  const keys=$$('#dialog[open] input[name=place]:checked').map(input=>input.value)
  if(!keys.length)return toast('Tick what should be forgotten.')
  const name=about,off=without
  confirmAction('Delete for good?',`What you ticked about “${name}” is deleted for good. This cannot be undone.`,'Delete for good',async()=>{
    const done=await action('forget.remove',{about:name,keys,...off.length?{without:off}:{}})
    if(!done.failed.length){dismiss();return toast('Forgotten.')}
    dialog('Not everything could be deleted',`<ul>${done.failed.map(line=>`<li>${h(line)}</li>`).join('')}</ul>
      ${cannot(done.cannot)}`,{form:false,width:520})
  },true)
})
