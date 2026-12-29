// The page a person writes in: its name, its blocks or cells, and saving against the version seen.
// Unsaved words are kept on this computer until they are saved or thrown away, also when the person
// switches workspace or quits. Nothing is written over silently.
import {s,get,all,mine,action,navigate,draw} from './state.js'
import {h,toast,guard,fire,$} from './ui.js'
import {hooks} from './pages.js'
import {createEditor} from './page-editor.js'
import {createSheet} from './sheet.js'

const PREFIX='mercury.pageDraft/'
const drafts=new Map()
let warned=false
function kept(key) {
  if(!drafts.has(key))try{
    const draft=JSON.parse(localStorage.getItem(PREFIX+key))
    if(draft)drafts.set(key,draft)
  }catch{}
  return drafts.get(key)
}
function keep(key,draft) {
  drafts.set(key,draft)
  try{localStorage.setItem(PREFIX+key,JSON.stringify(draft))}
  catch{
    // An older copy would be misleading after a restart.
    try{localStorage.removeItem(PREFIX+key)}catch{}
    if(!warned)toast('Unsaved words could not be stored. Save before you quit.',true)
    warned=true
  }
}
function drop(key) {
  drafts.delete(key)
  try{localStorage.removeItem(PREFIX+key)}catch{}
}
// Signing out or closing the account takes unsaved words with it. Changing workspace does not.
window.addEventListener('workspace-changing',()=>{
  if(!s.closed)return
  drafts.clear()
  try{for(const key of Object.keys(localStorage))if(key.startsWith(PREFIX))localStorage.removeItem(key)}catch{}
})

/** Whether this person writes in this page here. */
export const editable=f=>f?.kind==='artifact'&&f.type==='Pages'&&mine(f)&&!f.folderId&&!f.uploaded&&!/^#!(slides|play)/.test(f.text||'')

const files=name=>all('artifact').filter(f=>name==='picture'?f.type==='Images':f.type==='Pages'&&!f.template)
  .map(f=>({id:f.id,name:f.name}))

const same=(a,b)=>a.text===b.text&&a.name===b.name&&a.working===b.working&&
  JSON.stringify(a.table)===JSON.stringify(b.table)
const wording=f=>({text:f.text,name:f.name,table:f.table||null,working:!!f.working})

export function pageSurface(file) {
  const key=s.session.user.address+'/'+s.ws.id+'|'+file.id
  let stored=wording(file)
  let draft=kept(key)
  if(draft&&same(draft,stored))draft=null
  if(!draft)drop(key)
  // A newer version with the same words, such as one marked as a template, is not a conflict.
  const conflict=!!draft&&draft.version!==file.version&&!same(draft.base,stored)
  let state=draft?{text:draft.text,name:draft.name,table:draft.table,working:draft.working}:{...stored}
  let version=conflict?draft.version:file.version

  const root=document.createElement('div')
  root.className='page-surface'
  root.innerHTML=`<div class="page-bar flex wrap">
      <input class="page-name" aria-label="Page name" maxlength="180" value="${h(state.name)}">
      <small class="page-state" role="status"></small>
      <div class="fill"></div>
      <label class="check"><input type="checkbox" class="page-working" ${state.working?'checked':''}>Working file</label>
      ${file.table?'':'<button type="button" class="quiet" data-page="plain" aria-pressed="false">Plain text</button>'}
      <button type="button" class="quiet" data-page="undo" disabled>Undo</button>
      <button type="button" class="quiet" data-page="redo" disabled>Redo</button>
      <button type="button" class="primary" data-page="save">Save</button></div>
    ${conflict?`<div class="page-conflict" role="alert"><p>This page changed after you started. Your text is still here and nothing was overwritten.</p>
      <button type="button" class="btn" data-page="keep">Save mine as a copy</button>
      <button type="button" class="btn" data-page="discard">Discard my text</button></div>`:''}`

  const note=()=>{
    const dirty=!same(state,stored)
    if(dirty)keep(key,{...state,version,base:conflict?draft.base:stored})
    else drop(key)
    $('.page-state',root).textContent=dirty?'Not saved':''
    $('[data-page=save]',root).disabled=!dirty||conflict
  }
  const steps=()=>['undo','redo'].forEach(name=>$(`[data-page=${name}]`,root).disabled=!body.can(name))
  let saving=false
  async function save() {
    if(saving||conflict||same(state,stored))return
    saving=true
    try{
      const sent={...state}
      const made=await action('artifact.edit',{id:file.id,version,name:sent.name,text:sent.text,working:sent.working,
        ...(file.table?{table:sent.table}:{})})
      stored={...sent,name:made?.name??sent.name}
      version=made?.version??version+1
      if(state.name===sent.name)$('.page-name',root).value=state.name=stored.name
      // Words typed while it was saving stay, now against the version just made.
      const later=kept(key)
      if(later&&!same(later,sent))keep(key,{...later,version,base:stored})
      else drop(key)
      $('.page-state',root).textContent=same(state,stored)?'':'Not saved'
      $('[data-page=save]',root).disabled=same(state,stored)
      toast('Saved')
    }finally{
      saving=false
      // The reader now looks at the version the workspace holds.
      draw()
    }
  }
  const options={hooks,files,save:guard(save),change:(text,table)=>{
    state={...state,text,...(table?{table}:{})}
    note()
    steps()
  }}
  const body=file.table?createSheet(state.text,state.table,options):createEditor(state.text,options)
  // A table writes its own CSV, so what was stored is compared in the same form.
  root.append(body.element)
  $('.page-name',root).oninput=event=>{
    state={...state,name:event.target.value}
    note()
  }
  $('.page-working',root).onchange=event=>{
    state={...state,working:event.target.checked}
    note()
  }
  root.addEventListener('click',guard(async event=>{
    const name=event.target.closest('[data-page]')?.dataset.page
    if(!name)return
    if(name==='plain'){
      const on=body.plain()
      const toggle=$('[data-page=plain]',root)
      toggle.textContent=on?'Formatted':'Plain text'
      toggle.setAttribute('aria-pressed',on)
    }else if(name==='undo')body.undo()
    else if(name==='redo')body.redo()
    else if(name==='save')await save()
    else if(name==='discard'){
      drop(key)
      await fire('retry-page')
    }else if(name==='keep'){
      const copy=await action('artifact.create',{name:(state.name+' (my copy)').slice(0,180),text:state.text,type:'Pages',
        ...(state.working?{working:true}:{}),...(state.table?{table:state.table}:{})})
      drop(key)
      navigate('pages/'+copy.id)
    }
  }))
  note()
  return {
    element:root,restore:()=>body.restore(),destroy:()=>body.destroy(),
    saving:()=>saving,
    /**
     * A newer version of the same words, from this save, a template mark or new access, keeps this
     * surface with its cursor and undo. False when it has to be built again.
     */
    adopt(next) {
      if(!editable(next)||!same(wording(next),stored))return false
      if(!conflict){
        version=next.version
        note()
      }
      return true
    }
  }
}
