// The page a person writes in: its name, its blocks or cells, and saving against the version seen.
// Unsaved words stay in this window when the person goes elsewhere. Nothing is written over silently.
import {s,get,all,mine,action,navigate} from './state.js'
import {h,toast,guard,fire,$} from './ui.js'
import {hooks} from './pages.js'
import {createEditor} from './page-editor.js'
import {createSheet} from './sheet.js'

const drafts=new Map()
window.addEventListener('workspace-changing',()=>drafts.clear())

/** Whether this person writes in this page here. */
export const editable=f=>f?.kind==='artifact'&&f.type==='Pages'&&mine(f)&&!f.folderId&&!f.uploaded&&!/^#!(slides|play)/.test(f.text||'')

const files=name=>all('artifact').filter(f=>name==='picture'?f.type==='Images':f.type==='Pages'&&!f.template)
  .map(f=>({id:f.id,name:f.name}))

const same=(a,b)=>a.text===b.text&&a.name===b.name&&JSON.stringify(a.table)===JSON.stringify(b.table)

export function pageSurface(file) {
  const key=s.ws.id+'|'+file.id
  const stored={text:file.text,name:file.name,table:file.table||null}
  let draft=drafts.get(key)
  if(draft&&same(draft,stored))draft=null
  if(!draft)drafts.delete(key)
  const conflict=!!draft&&draft.version!==file.version
  let state=draft?{text:draft.text,name:draft.name,table:draft.table}:{...stored}
  const version=draft?.version??file.version

  const root=document.createElement('div')
  root.className='page-surface'
  root.innerHTML=`<div class="page-bar flex wrap">
      <input class="page-name" aria-label="Page name" maxlength="180" value="${h(state.name)}">
      <small class="page-state" role="status"></small>
      <div class="fill"></div>
      ${file.table?'':'<button type="button" class="quiet" data-page="plain" aria-pressed="false">Plain text</button>'}
      <button type="button" class="quiet" data-page="undo">Undo</button>
      <button type="button" class="quiet" data-page="redo">Redo</button>
      <button type="button" class="primary" data-page="save">Save</button></div>
    ${conflict?`<div class="page-conflict" role="alert"><p>This page changed after you started. Your text is still here and nothing was overwritten.</p>
      <button type="button" class="btn" data-page="keep">Save mine as a copy</button>
      <button type="button" class="btn" data-page="discard">Discard my text</button></div>`:''}`

  const note=()=>{
    const dirty=!same(state,stored)
    if(dirty)drafts.set(key,{...state,version})
    else drafts.delete(key)
    $('.page-state',root).textContent=dirty?'Not saved':''
    $('[data-page=save]',root).disabled=!dirty||conflict
  }
  let saving=false
  async function save() {
    if(saving||conflict||same(state,stored))return
    saving=true
    try{
      const sent={...state}
      const made=await action('artifact.edit',{id:file.id,version,name:sent.name,text:sent.text,working:!!file.working,
        ...(file.table?{table:sent.table}:{})})
      // Words typed while it was saving stay, now against the version just made.
      const later=drafts.get(key)
      if(later&&!same(later,sent))drafts.set(key,{...later,version:made?.version??version+1})
      else drafts.delete(key)
      toast('Saved')
    }finally{saving=false}
  }
  const options={hooks,files,save:guard(save),change:(text,table)=>{
    state={...state,text,...(table?{table}:{})}
    note()
  }}
  const body=file.table?createSheet(state.text,state.table,options):createEditor(state.text,options)
  // A table writes its own CSV, so what was stored is compared in the same form.
  root.append(body.element)
  $('.page-name',root).oninput=event=>{
    state={...state,name:event.target.value}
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
      drafts.delete(key)
      await fire('retry-page')
    }else if(name==='keep'){
      const copy=await action('artifact.create',{name:(state.name+' (my copy)').slice(0,180),text:state.text,type:'Pages',
        ...(state.table?{table:state.table}:{})})
      drafts.delete(key)
      navigate('pages/'+copy.id)
    }
  }))
  note()
  return {element:root,restore:()=>body.restore(),destroy:()=>body.destroy()}
}
