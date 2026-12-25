import {sendButton} from './company-send.js'
import {signalDraft} from './companion.js'
import {ValidationError} from './validation.js'
import {s,all,get,mine,who,action,afterDraw,lead,mainThread,navigate,draft,path} from './state.js'
import {scopeLabel,readRecord,readAudience,wireAudience,audience} from './records.js'
import {teamRows} from './team-share.js'
import {resource,api,download} from './api.js'
import {icon} from './icons.js'
import {makerName,fileIcons,libraryFiles} from './artifacts.js'
import {prose,focusComposer} from './conversation.js'
import {$,$$,h,ib,on,button,fire,field,checkbox,area,rev,date,clock,row,menu,dialog,dismiss,footer,confirmAction,disabled,guard,toast} from './ui.js'
import {hasPreview,activateDocument} from './document-view.js'
import {newPage,tableSource,documentSource} from './page-tools.js'
import {editable} from './page-view.js'
import {publicButton} from './outside-links.js'
import {readTable,parseCsv,exportRows,writeCsv} from './sheet.js'
import {renderPage,activatePage,pageHelp} from './pages.js'

function sequence(f) {
  if(s.page==='artifacts') return libraryFiles()
  if(['Files','Drafts'].includes(s.rail)) {
    const target=get(s.id)||lead()
    return all('artifact').filter(i=>(target.kind==='room'?i.room===target.id:!i.room && i.agent===target.id)
      && (s.rail==='Drafts'?i.type==='Drafts':i.type!=='Drafts' && (!s.catalog.kinds.includes(s.pane) || i.type===s.pane)))
      .sort((a,b)=>b.updated-a.updated)
  }
  return [f]
}
function previewBody(f) {
  if(hasPreview(f))return '<section class="formatted-document" aria-label="Document preview"></section>'
  const src=resource(s.ws.id,f.id)
  switch(f.type){
    case 'Images': return `<img class="file-image" src="${src}" alt="${h(f.name)}">`
    case 'Video': return `<video controls playsinline preload="metadata" src="${src}" aria-label="${h(f.name)}"></video>`
    case 'Audio': return `<audio controls preload="metadata" src="${src}" aria-label="${h(f.name)}"></audio>`
    case 'Pages': return f.table?readTable(f.text,f.table):renderPage(f.text)
    case 'Drafts': return f.mail?`<article class="page-text">
      <h3>${h(f.mail.subject)}</h3><p>To · ${h(f.mail.to.join(', '))}</p>${f.mail.cc.length?`<p>Cc · ${h(f.mail.cc.join(', '))}</p>`:''}
      <small>Stored locally · Not sent</small><hr><p class="prewrap">${h(f.text)}</p></article>`:`<article class="page-text">${prose(f.text)}</article>`
    default: return f.text?`<pre>${h(f.text)}</pre>`:'<p class="muted">No text could be read from this file. Download it to open it in another app.</p>'
  }
}
const saveLink=(f,fmt,label,more='')=>`<a class="btn" download${more} href="${resource(s.ws.id,f.id,fmt,false)}">${icon('Download',15)}${label}</a>`
export function toolbar(f,here=false){
  const edit=mine(f)
  const page=f.type==='Pages'
  const scope=edit&&!f.room&&!f.folderId&&!f.folderCopy&&!f.mail?button(icon(f.scope==='workspace'?'UsersRound':'Lock',14)+h(scopeLabel(f))+icon('ChevronDown',13),'file-sharing',f.id,'btn'):`<span class="pill">${h(scopeLabel(f))}</span>`
  const agent=get(f.lastEdit?.agent)
  const edited=edit&&page&&f.lastEdit?`<span class="page-edited flex">Edited by ${h(agent?.name||get(f.lastEdit.job)?.agentName||'agent')}
    ${button('Undo','undo-page',[f.id,f.version,f.lastEdit.revision].join('|'),'link')}</span>`:''
  return `<div class="flex wrap file-tools">${scope}${edited}
    ${f.folderId?button(icon('Folder',14)+'Synced file','go','brain/folder/'+f.folderId,'btn'):
      !edit?`<span class="pill">Read-only</span>`:here?'':button(icon('Pencil',14)+(f.uploaded?'Rename':'Edit'),'file-editor',f.id,'btn')}
    ${edit&&page?button(f.template?'Remove from templates':'Save as template','template-toggle',f.id,'quiet'):''}
    ${button(icon('Folder',14)+'Move to folder','page-move',f.id,'quiet','aria-haspopup="menu"')}
    ${edit&&tableSource(f)?button('Make an editable table','make-table',f.id,'btn'):''}
    ${edit&&documentSource(f)?button('Make an editable page','make-document',f.id,'btn'):''}
    ${edit&&f.type==='Drafts'?button(f.mail?'Copy body to a page':'Save as page','file-promote',f.id,'btn'):''}
    ${edit?button('Earlier versions','history',f.id,'quiet'):''}
    ${edit&&page?publicButton(f):''}
    <div class="fill"></div>${page?button('Export'+icon('ChevronDown',14),'file-export',f.id,'btn'):saveLink(f,'original',f.mail?'Download .eml':'Download')}
    ${sendButton('file',f.id)}
    ${edit?ib('Copy','Make a copy','file-copy',f.id):''}
    ${edit&&!f.folderId?ib('Trash2',page?'Delete page':'Delete file','delete-file',f.id):''}</div>`
}
function renderPreview(f){
  const list=sequence(f),pos=list.findIndex(x=>x.id===f.id)
  const adjacent=(delta,dir,title)=>{
    const other=pos>=0?list[pos+delta]:null
    return ib(dir,title,'preview',other?.id||'',delta>0?'next-file':'previous-file',17,disabled(!other))
  }
  const size=f.size>=1000000?(f.size/1000000).toFixed(2)+' MB':Math.max(1,Math.round(f.size/1000))+' KB'
  const maker=makerName(f)
  const thread=get(f.thread),job=get(f.job)
  const assistant=get(f.agent)||get(f.maker)||lead()
  const ask=!f.room && (!f.agent||get(f.agent)) && !assistant?.archived
  const box=dialog(f.name,`${toolbar(f)}<div class="flex wrap"><small>
    ${h(f.type)} · ${size} · ${h(maker)} · ${date(f.updated)} at ${clock(f.updated)} · v${f.version}
    ${f.working?' · Working file':''}</small></div>
    ${f.notice?`<p class="dialog-hint">${h(f.notice)}</p>`:''}
    <p class="dialog-hint playback-warning" role="status" hidden>There’s no preview for this file in this browser. Download it to open it in another app.</p>
    <div class="preview-frame" tabindex="0" data-record="${f.id}" data-ver="${f.version}">${previewBody(f)}</div>
    <footer class="flex wrap">${adjacent(-1,'ChevronLeft','Previous file')}${pos>=0?`<small>${pos+1} of ${list.length}</small>`:''}${adjacent(1,'ChevronRight','Next file')}
      <div class="fill"></div>
      ${f.uploaded && !f.folderCopy && mine(f) && !['Video','Audio','Other'].includes(f.type)?button('Add to Brain','source-file',f.id,'quiet'):''}
      ${thread && job?button(icon('MessageCircle')+'From '+h(maker),'job',job.id,'btn'):''}
      ${f.type==='Pages'&&mine(f)&&!f.room?button(icon('MessagesSquare')+'Page chat','open-page',f.id,'btn'):
        ask&&f.type!=='Other'?button('Ask '+h(assistant.name),'ask-file',f.id,'btn'):''}
    </footer>`,{form:false,width:996,cls:'file-preview'})
  const media=$('video,audio,img',box)
  if(media) {
    media.onerror=()=>{$('.playback-warning',box).hidden=false}
    if(media.error) media.onerror()
  }
  activateDocument(box,f)
  activatePage(box)
}
on('preview',key=>readRecord(key,renderPreview))
afterDraw(()=>{
  const viewer=$('#dialog[open] .preview-frame')
  if(!viewer) return
  const item=get(viewer.dataset.record)
  if(!item) {
    dismiss()
    toast('This file is no longer available.',true)
  } else if(+viewer.dataset.ver!==item.version){
    const tools=$('.file-tools')
    if(tools){
      viewer.querySelector('.formatted-document')?.replaceChildren('Reopen this file to view its latest version.')
      tools.outerHTML=`<div class="flex">This file has changed. ${button('Reload','preview',item.id,'btn')}</div>`
    }
  }
})
document.addEventListener('keydown',event=>{
  if(!$('#dialog.file-preview[open]') || $('#popover') || event.target.closest('audio,video,textarea,input,.slides')) return
  const next=event.key==='ArrowRight'?'.next-file':event.key==='ArrowLeft'?'.previous-file':''
  if(next && !event.altKey && !event.ctrlKey && !event.metaKey) {
    event.preventDefault()
    $(next)?.click()
  }
})
on('ask-file',key=>{
  const f=get(key),agent=get(f.agent)||get(f.maker)||lead()
  const thread=mainThread(agent.id)
  if(!thread||thread.closed) throw new ValidationError('Open this agent’s main chat first.')
  const d=draft(thread.id)
  if(!d.attachments.includes(key)&&d.attachments.length>=20)throw new ValidationError('Attach up to 20 files to one message.')
  if(!d.attachments.includes(key)) d.attachments.push(key)
  d.nonce=null
  d.delegate=''
  d.handoff=''
  d.skill=''
  signalDraft(thread.id)
  navigate('agents/'+agent.id)
  requestAnimationFrame(()=>focusComposer(thread.id))
})
on('table-export',async key=>{
  const f=await api(path()+'/item/'+encodeURIComponent(key))
  download(f.name.toLowerCase().endsWith('.csv')?f.name:f.name+'.csv',writeCsv(exportRows(parseCsv(f.text))),'text/csv')
})
on('file-export', (key,el)=>{
  const f=get(key)
  if(f.table)return menu(el,row('Download','CSV, values only','table-export',key)+saveLink(f,'xlsx','Excel, with formulas'),
    {width:210,label:'Export'})
  menu(el,[['md','Markdown'],['txt','Plain text'],['pdf','PDF'],['docx','Word']].map(([fmt,label])=>
    saveLink(f,fmt,label,fmt==='pdf'?` data-cmd="pdf-export" data-key="${h(f.id)}"`:'')).join(''),{width:186,label:'Export'})
})
// A PDF can be refused, for letters it has no font for. It is fetched first, so that the reason is
// read on the screen instead of being saved as the file.
on('pdf-export',async(key,el,event)=>{
  event.preventDefault()
  const f=get(key),response=await fetch(resource(s.ws.id,key,'pdf',false))
  if(!response.ok)throw new ValidationError((await response.json().catch(()=>({}))).detail||'This PDF could not be made.')
  download(f.name+'.pdf',await response.blob(),'application/pdf')
})
on('file-copy',key=>{
  const f=get(key)
  dialog('Make a copy',`${field('name','Name','Copy of '+f.name,'required maxlength="180" autofocus')}
    ${f.folderCopy?'<p class="muted">Only you can see this copy.</p>':f.scope==='private'?audience(f):`<p class="muted">Visible to ${h(scopeLabel(f))}</p>`}
    ${footer('Make a copy')}`,{
    init:wireAudience, submit:async vals=>{
      const opts=f.scope==='private'&&!f.folderCopy?readAudience(vals):{scope:f.scope,agent:f.agent,room:f.room}
      const result=await action('artifact.copy',{...rev(f),...opts,name:vals.name})
      return fire('preview',result.id)
    }
  })
})
on('file-sharing',(key,el)=>{
  const f=get(key)
  // With a team chosen, "Just me" takes the team away.
  const opts=['private','workspace'].map(v=>row(v==='private'?'Lock':'UsersRound',v==='private'?'Just me':'Everyone in the workspace',
    v==='private'&&f.sharedTeam?'team-share':'file-share',key+'|'+(v==='private'&&f.sharedTeam?'':v),v===f.scope&&!f.sharedTeam?icon('Check'):''))
  menu(el,opts.join('')+teamRows(f),{width:275,label:`Who can see this ${noun(f)}?`})
})
const noun=f=>f.type==='Pages'?'page':'file'
on('file-share',value=>{
  const [key,scope]=value.split('|'),f=get(key)
  if(scope===f.scope) return
  const after=scope==='workspace'?`Everyone in the workspace can ${f.type==='Pages'?'read and export':'open and download'} this ${noun(f)}. Private conversations stay private.`:
    `Other members will lose access to this ${noun(f)}. Copies already downloaded will remain.`
  confirmAction('Change access?',after,'Change access',async()=>{
    await action('artifact.share',{...rev(f),scope})
    if(s.page!=='pages'||s.id!==key)await fire('preview',key)
  })
})
on('delete-file',key=>{
  const f=get(key)
  confirmAction('Delete '+f.name+'?', 'This takes the '+noun(f)+' and its saved versions away from everyone who has access, and ends its public link. '+
    (mine(f)?'You':'Its owner')+' can restore it from Recently deleted on the Artifacts page for 30 days.','Delete',async()=>{
    await action('artifact.delete',rev(f))
    if(s.page==='pages'&&s.id===key)navigate('artifacts')
    toast('Deleted')
  },true)
})
on('file-promote',async key=>{
  const output=await action('draft.promote',rev(get(key)))
  await fire('preview',output.id)
})
function editor(f,type){
  const existing=!!f.id
  const page=type==='Pages'
  dialog(existing?'Edit '+f.name:page?'New page':'New text file',`
    ${field('name','Name',f.name,'required autofocus maxlength="180"')}
    ${f.uploaded?'':area('text',page?'Page content':'Contents',f.text,'maxlength="250000" rows="13"')}
    ${page?pageHelp():''}
    ${!existing?audience():''}
    ${checkbox('working','Working file',f.working)}
    ${footer(existing?'Save changes':page?'Create page':'Create file')}`,{
    cls:'file-editor',width:786,init:wireAudience,submit:async vals=>{
      const values={name:vals.name,text:vals.text,working:!!vals.working}
      const updated=existing?await action('artifact.edit',{...values,...rev(f)}):await action('artifact.create',{...values,...readAudience(vals),type})
      if(s.page!=='pages'||s.id!==updated.id)await fire('preview',updated.id)
    }})
}
on('file-editor',key=>{
  const f=get(key)
  if(!f)return key&&key!=='Pages'?editor({},key):newPage()
  // Only the whole record says whether a page is one to write in: slides keep their source editor.
  return readRecord(key,found=>{
    if(editable(found))return navigate('pages/'+found.id)
    if(found.table)throw new ValidationError('This table can only be read here.')
    return editor(found,found.type)
  })
})
