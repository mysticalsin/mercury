// New pages and templates, page folders, and turning a file into something that can be edited.
import {s,all,get,mine,action,navigate,path,draw} from './state.js'
import {api} from './api.js'
import {icon} from './icons.js'
import {on,h,button,ib,row,menu,dialog,field,footer,checkbox,rev,toast,confirmAction,guard,selected,fire} from './ui.js'
import {audience,wireAudience,readAudience} from './records.js'
import {ValidationError} from './validation.js'
import {fromHtml} from './markdown.js'
import {parseCsv,writeCsv,fromOutside,MOST} from './sheet.js'

const TEXT=250000
const newTable=()=>({widths:[],heading:true})

export function newPage() {
  const templates=all('artifact').filter(f=>f.type==='Pages'&&f.template&&mine(f))
  dialog('New page',`<div class="stack page-kinds">
    ${button(icon('FileText')+'<span>Document</span>','page-kind','document','menu-item')}
    ${button(icon('Table2')+'<span>Table</span>','page-kind','table','menu-item')}
    ${templates.length?'<h4>Your templates</h4>':''}
    ${templates.map(f=>button(icon(f.table?'Table2':'FileText')+`<span class="clip">${h(f.name)}</span>`,'page-kind',f.id,'menu-item')).join('')}</div>`,{form:false})
}
on('page-kind',kind=>{
  const template=kind==='document'||kind==='table'?null:get(kind)
  const title=kind==='table'?'New table':template?'New page from '+template.name:'New document'
  dialog(title,`${field('name','Name','','required autofocus maxlength="180"')}${audience()}
    ${checkbox('working','Working file',false)}${footer('Create page')}`,{
    init:wireAudience,submit:async vals=>{
      const source=template?await api(path()+'/item/'+encodeURIComponent(template.id)):null
      const table=source?source.table:kind==='table'?newTable():null
      const made=await action('artifact.create',{name:vals.name,text:source?.text||'',working:!!vals.working,
        ...readAudience(vals),type:'Pages',...(table?{table}:{})})
      navigate('pages/'+made.id)
    }
  })
})

// Turning a file into a page.
const extension=f=>f.fileFormat||(f.name.includes('.')?f.name.split('.').at(-1).toLowerCase():'')
const TABLES=['csv','tsv','xlsx']
const DOCUMENTS=['txt','md','markdown','docx','html','htm']
export const tableSource=f=>f.type!=='Pages'&&['Documents','Text and code'].includes(f.type)&&TABLES.includes(extension(f))
export const documentSource=f=>f.type!=='Pages'&&['Documents','Text and code'].includes(f.type)&&
  (DOCUMENTS.includes(extension(f))||(f.type==='Text and code'&&!extension(f)))

const markdownCell=text=>String(text).replace(/\r?\n/g,' ').replaceAll('|','\\|')
export function wordMarkdown(blocks) {
  let out='',last=''
  for(const [tag,value] of blocks){
    let text
    if(tag==='table'){
      const width=Math.max(1,...value.map(cells=>cells.length))
      const line=cells=>'| '+Array.from({length:width},(_,i)=>markdownCell(cells[i]||'')).join(' | ')+' |'
      text=[line(value[0]||[]),'|'+' --- |'.repeat(width),...value.slice(1).map(line)].join('\n')
    }else text=({h2:'# ',h3:'## ',h4:'### ',bullet:'- ',blockquote:'> '}[tag]||'')+value.replace(/\r?\n/g,' ')
    out+=(out?tag==='bullet'&&last==='bullet'?'\n':'\n\n':'')+text
    last=tag
  }
  return out?out+'\n':''
}
const preview=(f,more='')=>api(path()+'/preview/'+f.id+'?version='+f.version+'&index=0'+more)
async function tableText(file) {
  const format=extension(file)
  let rows
  if(format==='xlsx'){
    // What each cell worked out to, not its formula.
    const view=await preview(file,'&values=true')
    if(view.clipped||view.rows.at(-1)?.[0]>MOST)throw new ValidationError('This sheet is too large to turn into a table.')
    if(view.count>1)toast('Only the first sheet was brought over.')
    // Each row keeps its number, so empty and hidden rows do not move the ones below.
    rows=Array.from({length:view.rows.at(-1)?.[0]||0},()=>[])
    for(const [number,cells] of view.rows)rows[number-1]=cells
  }else{
    const full=await api(path()+'/item/'+encodeURIComponent(file.id))
    if(full.text.length>=TEXT)throw new ValidationError('This file is too large to turn into a table.')
    rows=parseCsv(full.text,format==='tsv'?'\t':',')
  }
  const text=writeCsv(fromOutside(rows))
  if(rows.length*Math.max(1,...rows.map(cells=>cells.length))>MOST||text.length>TEXT)
    throw new ValidationError('A table holds up to 20,000 cells and 250,000 characters.')
  return text
}
async function documentText(file) {
  const format=extension(file)
  if(format==='docx'){
    const view=await preview(file)
    if(view.clipped)toast('Only the first part was brought over.')
    return wordMarkdown(view.blocks)
  }
  const full=await api(path()+'/item/'+encodeURIComponent(file.id))
  if(full.notice)toast(full.notice)
  return format==='html'||format==='htm'?fromHtml(full.text):full.text
}
async function convert(id,table) {
  const file=get(id)
  const text=table?await tableText(file):await documentText(file)
  if(!text.trim())throw new ValidationError('There are no words in this file to bring over.')
  if(text.length>TEXT)throw new ValidationError('A page holds up to 250,000 characters.')
  const made=await action('artifact.create',{name:(file.name.replace(/\.[^.]+$/,'')||file.name).slice(0,180),text,type:'Pages',
    scope:file.room?'room':file.scope,room:file.room||'',agent:file.agent||'',...(table?{table:newTable()}:{})})
  navigate('pages/'+made.id)
}
on('make-table',id=>convert(id,true))
on('make-document',id=>convert(id,false))
on('template-toggle',id=>{
  const f=get(id)
  return action('artifact.template',{...rev(f),on:!f.template})
})

// Folders. They are only the person's own order.
const folders=()=>all('pageFolder').filter(mine).sort((a,b)=>a.name.localeCompare(b.name))
/** Folders in reading order, each with its depth. */
export function tree(list=folders()) {
  const out=[],seen=new Set()
  const walk=(parent,depth)=>{
    for(const folder of list)if((folder.parent||'')===parent&&!seen.has(folder.id)){
      seen.add(folder.id)
      out.push([folder,depth])
      walk(folder.id,depth+1)
    }
  }
  walk('',0)
  return out
}
export function folderNav(open) {
  return `<h4 class="pfolder-head">Folders ${ib('FolderPlus','New folder','pfolder-new','','',14)}</h4>
    ${tree().map(([folder,depth])=>`<div class="pfolder-row" data-pfolder="${h(folder.id)}" draggable="true" style="--depth:${depth}">
      ${button(icon('Folder',14)+`<span class="clip">${h(folder.name)}</span>`,'file-folder',folder.id,'file-category'+selected(folder.id===open),`aria-pressed="${folder.id===open}"`)}
      ${ib('Ellipsis','Folder actions: '+folder.name,'pfolder-menu',folder.id,'',14,'aria-haspopup="menu"')}</div>`).join('')}`
}
export const inFolder=(file,id)=>!!get(id)?.pages?.includes(file.id)
function naming(title,value,submit) {
  dialog(title,field('name','Folder name',value,'required autofocus maxlength="80"')+footer('Save'),{submit:vals=>submit(vals.name)})
}
on('pfolder-new',()=>naming('New folder','',name=>action('pagefolder.create',{name,parent:''})))
on('pfolder-menu',(id,el)=>menu(el,row('FolderPlus','New folder inside','pfolder-inside',id)+row('Pencil','Rename','pfolder-rename',id)+
  row('Move','Move to','pfolder-move',id)+row('Trash2','Delete folder','pfolder-delete',id),{width:210,label:'Folder actions'}))
on('pfolder-inside',id=>naming('New folder','',name=>action('pagefolder.create',{name,parent:id})))
on('pfolder-rename',id=>naming('Rename folder',get(id).name,name=>action('pagefolder.rename',{...rev(get(id)),name})))
on('pfolder-move',id=>{
  const inside=new Set([id])
  for(const [folder] of tree())if(inside.has(folder.parent))inside.add(folder.id)
  const choices=[['','Top level'],...tree().filter(([f])=>!inside.has(f.id)).map(([f,depth])=>[f.id,'\u2003'.repeat(depth)+f.name])]
  dialog('Move folder',`<div class="stack">${choices.map(([to,label])=>button(h(label),'pfolder-moved',id+'|'+to,'menu-item')).join('')}</div>`,{form:false})
})
on('pfolder-moved',async value=>{
  const [id,parent]=value.split('|')
  await action('pagefolder.move',{...rev(get(id)),parent})
  await fire('dismiss')
})
on('pfolder-delete',id=>confirmAction('Delete the folder '+get(id).name+'?','Files and folders inside it move up one level. Nothing in it is deleted.','Delete folder',async()=>{
  if(s.filters.library?.folder===id)s.filters.library.folder=''
  await action('pagefolder.delete',rev(get(id)))
},true))
on('file-folder',id=>{
  const f=s.filters.library
  Object.assign(f,{folder:f.folder===id?'':id,kind:'All',target:''})
  draw(true)
})
on('page-move',(id,el)=>{
  const here=folders().find(folder=>folder.pages.includes(id))?.id||''
  const choices=[['','No folder'],...tree().map(([f,depth])=>[f.id,'\u2003'.repeat(depth)+f.name])]
  menu(el,choices.map(([to,label])=>row('',label,'page-put',id+'|'+to,to===here?icon('Check'):'')).join('')+
    row('FolderPlus','New folder','pfolder-for',id),{width:220,label:'Move to folder'})
})
async function put(page,folder) {
  await action('pagefolder.put',{page,folder})
  toast(folder?'Moved to '+get(folder).name:'Taken out of the folder')
}
on('page-put',value=>put(...value.split('|')))
on('pfolder-for',page=>naming('New folder','',async name=>{
  const made=await action('pagefolder.create',{name,parent:''})
  await put(page,made.id)
}))

// Dragging a page or a folder onto a folder. "All files" is the top level.
const DRAG=['text/x-page','text/x-folder']
const target=event=>event.target.closest?.('[data-pfolder],.library-nav [data-cmd="file-kind"][data-key="All"]')
document.addEventListener('dragstart',event=>{
  const page=event.target.closest?.('[data-page-id]'),folder=event.target.closest?.('[data-pfolder]')
  if(page)event.dataTransfer.setData('text/x-page',page.dataset.pageId)
  else if(folder)event.dataTransfer.setData('text/x-folder',folder.dataset.pfolder)
})
document.addEventListener('dragover',event=>{
  if(target(event)&&DRAG.some(type=>event.dataTransfer.types.includes(type)))event.preventDefault()
})
document.addEventListener('drop',guard(async event=>{
  const onto=target(event)
  if(!onto)return
  const [page,folder]=DRAG.map(type=>event.dataTransfer.getData(type))
  if(!page&&!folder)return
  event.preventDefault()
  const to=onto.dataset.pfolder||''
  if(page)await put(page,to)
  else if(folder!==to)await action('pagefolder.move',{...rev(get(folder)),parent:to})
}))
