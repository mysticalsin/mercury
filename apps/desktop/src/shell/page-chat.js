import {ring} from './model-card.js'
// The live reader and the discussion use separate data sources. Never keep
// an old page rendered after a revision, removal or workspace change.
import {s,get,mine,all,afterDraw,draw,action,navigate,path,refresh,draft} from './state.js'
import {api} from './api.js'
import {icon,face} from './icons.js'
import {messages,composer,focusComposer} from './conversation.js'
import {toolbar} from './preview.js'
import {renderPage,activatePage} from './pages.js'
import {pageSurface,editable} from './page-view.js'
import {readTable} from './sheet.js'
import {frame} from './shell.js'
import {$,h,on,fire,ib,button,empty,menu,row,rev,disabled,toast,confirmAction} from './ui.js'

const key=f=>f.workspace+'|'+f.id+'|'+f.version
const threadFor=f=>all('thread').find(t=>t.type==='page'&&t.page===f.id&&mine(t))
const inPage=f=>s.ws?.id===f.workspace && s.page==='pages' && s.id===f.id
let loaded=null
// A page being written in stays on screen while a newer version of it is checked.
const held=f=>!!loaded?.surface&&loaded.page===f.workspace+'|'+f.id
const shown=f=>!!loaded&&(loaded.key===key(f)||held(f))

function discussion(file){
  const t=threadFor(file)
  if(!t)return ''
  const a=get(t.target)
  if(!a)return ''
  const missing=!a.tools.includes('Artifacts')||!a.tools.includes('Attachments')
  const notice=a.archived?'Restore this agent to continue.':missing?'Enable Artifacts and Attachments to use this page.':''
  const model=button(icon('SquareTerminal',14)+`<span class="clip">${h(t.model||a.model)}</span>`+ring(t.model||a.model)+icon('ChevronDown',12),'model','thread|'+t.id,'model-chip')
  const permission=button(icon('Shield',14)+h(a.permission)+icon('ChevronDown',12),'permission',a.id,'permission-chip',disabled(!mine(a)))
  return `<aside class="page-discussion" aria-label="Page chat" style="--width:${s.ws.member.pageWidth}px">
    <div class="resize-panel" data-focus="resize-page" data-resize="pageWidth" tabindex="0" role="separator" aria-label="Resize page chat" aria-orientation="vertical" aria-valuemin="316" aria-valuemax="920" aria-valuenow="${s.ws.member.pageWidth}"></div>
    <div class="chat-title">${ib('ChevronLeft','Show page','page-switch','page','page-switch')}${face(a,24)}<strong class="clip">${h(a.name)}</strong><div class="fill"></div>
      <small>${icon('Lock',13)} Private chat</small>${ib('X','Close page chat','go','artifacts')}</div>
    <div class="page-tools flex">${permission}<div class="fill"></div>${model}</div>
    ${messages(t,'page')}
    ${notice?`<div class="chat-notice">${notice}${button('Manage','go','marketplace/yours','link')}</div>`:`
      <div class="page-commands flex">${button(icon('Pencil',14)+'Edit with '+h(a.name)+icon('ChevronDown',13),'page-commands',t.id,'btn','aria-haspopup="menu"')}
        <div class="fill"></div><small>Version ${file.version}</small></div>
      ${composer(t,'page')}`}
  </aside>`
}

function reader(f) {
  const content=shown(f)?loaded:null
  if(content?.error)return empty('FileText','Couldn’t open the page',h(content.error),button('Retry','retry-page',f.id,'btn'))
  if(!content?.element)return '<div class="load" role="status">Opening page…</div>'
  return '<div data-page-here></div>'
}
export function pageChat(){
  const f=get(s.id)
  if(f?.kind!=='artifact'||f.type!=='Pages')return frame('',empty('Lock','Page unavailable','Check this workspace and your access.',button('Artifacts','go','artifacts','btn')))
  const chat=discussion(f)
  const content=`<section class="page-document" aria-label="Page">
    <div class="chat-title">${ib('ChevronLeft','Back to Artifacts','go','artifacts')}${icon('FileText',18)}<h2 class="clip">${h(f.name)}</h2>
      <div class="fill"></div><small>Version ${f.version}</small>
      ${chat?button('Chat','page-switch','talk','btn page-switch'):
        mine(f)&&!f.room?threadFor(f)?'<small>Page chat unavailable</small>':button('Page chat','open-page',f.id,'btn'):''}</div>
    ${toolbar(f,held(f))}
    ${reader(f)}
  </section>${chat}`
  return frame('',content,'page-reader'+(chat?' with-discussion':'')+(s.filters.talking===f.id?' show-discussion':''))
}

const release=()=>{
  loaded?.surface?.destroy()
  loaded=null
}
window.addEventListener('workspace-changing',release)
afterDraw(()=>{
  const f=get(s.id)
  if(!s.ws||!$('.page-reader')||!f){release();return}
  if(shown(f)){
    const replace=$('[data-page-here]')
    if(replace){
      // Preserve the slide, any playback controls and reader scroll while
      // another thread causes a shell refresh.
      replace.replaceWith(loaded.element)
      if(!loaded.ready){
        loaded.ready=true
        activatePage(loaded.element)
      }
      // Putting an element back on screen moves it to its top, so where it was is set again.
      for(const [node,[top,left]] of loaded.scrolled){
        if(node.isConnected){node.scrollTop=top;node.scrollLeft=left}
      }
      loaded.surface?.restore()
    }
    if(loaded.key!==key(f))follow(f)
    return
  }
  loaded?.surface?.destroy()
  const request=loaded={key:key(f),page:f.workspace+'|'+f.id,scrolled:new Map()}
  api(path()+'/item/'+encodeURIComponent(f.id)).then(async file=>{
    if(loaded!==request||!inPage(f))return
    if(key(file)!==request.key){
      await refresh()
      if(loaded===request)throw new Error('The page changed. Reload the current version.')
      return
    }
    const el=document.createElement('div')
    el.className='preview-frame page-paper'
    el.setAttribute('role','region')
    el.setAttribute('aria-label',file.name)
    el.tabIndex=0
    el.addEventListener('scroll',event=>{
      request.scrolled.set(event.target,[event.target.scrollTop,event.target.scrollLeft])
    },true)
    if(editable(file)){
      request.surface=pageSurface(file)
      el.append(request.surface.element)
    }else el.innerHTML=file.table?readTable(file.text,file.table):renderPage(file.text)
    request.element=el
    draw()
  }).catch(error=>{
    if(loaded===request&&inPage(f)){
      request.error=error.message
      draw()
    }
  })
})
// The page on screen has a newer version. It is kept when its words are the ones being written on.
async function follow(f) {
  const request=loaded,wanted=key(f)
  // A save draws again when it is done.
  if(request.surface.saving()||request.following===wanted)return
  request.following=wanted
  try{
    const file=await api(path()+'/item/'+encodeURIComponent(f.id))
    if(loaded!==request||!inPage(f))return
    if(request.surface.saving())request.following=''
    else if(request.surface.adopt(file)){
      request.key=key(file)
      request.element.setAttribute('aria-label',file.name)
    }else{
      release()
      draw()
    }
  }catch{
    // Tried again at the next redraw.
    request.following=''
  }
}
on('retry-page',()=>{release();draw()})
on('page-switch',key=>{
  s.filters.talking=key==='talk'?s.id:''
  draw()
  $(key==='talk'?'.page-discussion textarea':'.page-paper')?.focus()
})
on('open-page',async id=>{
  const f=get(id)
  if(!threadFor(f))await action('page.chat',rev(f))
  if(s.ws?.id!==f.workspace)return
  s.filters.talking=id
  navigate('pages/'+id)
})
on('undo-page',key=>{
  const [id,version,revision]=key.split('|')
  const file=get(id)
  if(file?.version!==Number(version))return toast('The page changed. Open it again.',true)
  const note=file.scope==='workspace'?'Everyone in the workspace will see the restored text. ':''
  confirmAction('Undo this edit?',note+`Version ${revision} will become current. The latest edit will remain in Earlier versions.`,'Undo edit',async()=>{
    await action('restore',{...rev(file),revision:+revision})
    toast('Previous version restored')
    if(!inPage(file)){
      await fire('preview',id)
    }
  })
})
const examples=[
  ['Replace exact text','/replace exact text | new text'],
  ['Append a paragraph','/append '],
  ['Move a section to the top','/move-first '],
  ['Keep the first sentence per paragraph','/shorten'],
  ['Replace the entire page','/revise '],
  ['Rewrite with a local model','/rewrite '],
  ['Extract a summary','/summary'],
  ['Extract action items','/actions']
]
on('page-commands',(id,el)=>{
  const t=get(id),model=t.model||get(t.target).model
  menu(el,examples.map(([label,value],i)=>{
    const needs=value.startsWith('/rewrite')&&model==='Local tools'
    const readOnly=i<6&&get(t.target).permission==='Read only'
    return row('',label,'page-template',id+'|'+i,needs?'<small>Model required</small>':readOnly?'<small>Read only</small>':'',disabled(needs||readOnly))
  }).join(''),{above:true,width:336,label:'Page commands'})
})
on('page-template',key=>{
  const [id,index]=key.split('|')
  const text=draft(id).text
  if(text.trim())return toast('Send or clear your draft first.')
  focusComposer(id,'page',examples[index][1])
  const box=$('.page-discussion textarea')
  if(box&&index==='0')box.setSelectionRange(9,19)
})
