// A page as blocks. A block is shown formatted; a click turns it into a field with its own source.
import {split,join,kind,renderBlock,fromHtml,worthKeeping,MARKER} from './markdown.js'
import {icon} from './icons.js'
import {$,h,on,menu,row,dialog,dismiss,button} from './ui.js'

const CHOICES=[
  ['h1','Heading','# '],['h2','Smaller heading','## '],['h3','Small heading','### '],['ul','Bulleted list','- '],
  ['ol','Numbered list','1. '],['task','Task list','- [ ] '],['quote','Quote','> '],['code','Code','\x60\x60\x60\n\n\x60\x60\x60'],
  ['table','Table','| Column | Column |\n| --- | --- |\n|  |  |'],['divider','Divider','---'],
  ['picture','Picture from Files',''],['link','Link to a page','']
]
const lf=text=>text.replace(/\r\n?/g,'\n')
let current=null

/**
 * `options.change(text)` hears every edit, `options.save()` answers ⌘S, `options.hooks` draws links and
 * pictures, `options.files(kind)` lists `{id,name}` of pictures or pages to insert.
 */
export function createEditor(text,options={}) {
  const root=document.createElement('div')
  root.className='block-editor'
  const eol=text.match(/\r\n|\n|\r/)?.[0]||'\n'
  let doc=split(text),at=null,entered='',plain=false,focused=false
  let past=[],future=[],burst=0
  const value=()=>join(doc)
  const changed=()=>options.change?.(value())
  const encode=(typed,before)=>typed===lf(before)?before:typed.replaceAll('\n',eol)
  const offset=i=>doc.lead.length+doc.blocks.slice(0,i).reduce((n,b)=>n+b.src.length+b.gap.length,0)
  const indexAt=place=>{
    let end=doc.lead.length
    for(let i=0;i<doc.blocks.length;i++){
      end+=doc.blocks[i].src.length+doc.blocks[i].gap.length
      if(place<end)return i
    }
    return doc.blocks.length-1
  }
  const area=()=>$('textarea',root)
  function snapshot() {
    if(past.at(-1)!==value())past.push(value())
    if(past.length>200)past.shift()
    future=[]
  }
  function draw() {
    if(plain){
      root.innerHTML=`<textarea class="page-source" aria-label="Page text" spellcheck="true">\n${h(lf(value()))}</textarea>`
      return
    }
    if(!doc.blocks.length)doc.blocks.push({src:'',gap:''})
    root.innerHTML=doc.blocks.map((block,i)=>`<div class="block" data-i="${i}">
      <button type="button" class="block-handle" draggable="true" aria-label="Move block ${i+1}. Drag, or press Up or Down">${icon('GripVertical',14)}</button>
      ${i===at?`<textarea class="block-field" aria-label="Block ${i+1}" rows="1" spellcheck="true">\n${h(lf(block.src))}</textarea>`:
        `<div class="block-view page-text" tabindex="0" aria-label="Block ${i+1}. Press Enter to edit">${renderBlock(block.src,options.hooks)}</div>`}
    </div>`).join('')+'<button type="button" class="block-add">Add a block</button>'
    fit()
  }
  function fit() {
    const field=area()
    if(!field||plain)return
    field.style.height='auto'
    if(field.scrollHeight)field.style.height=field.scrollHeight+'px'
  }
  // Takes the edited block back into the page. An emptied block goes away.
  function settle() {
    if(at===null)return
    const block=doc.blocks[at]
    if(!block.src&&doc.blocks.length>1&&(entered||block.fresh)){
      if(at===doc.blocks.length-1)doc.blocks[at-1].gap=block.gap
      doc.blocks.splice(at,1)
    }
    at=null
    doc=split(value())
  }
  function focus(start,end=start) {
    const field=area()
    if(!field)return
    field.focus({preventScroll:false})
    focused=true
    const max=field.value.length
    field.setSelectionRange(Math.min(start??max,max),Math.min(end??max,max))
  }
  function edit(i,caret=null) {
    if(i<0||i>=doc.blocks.length)return
    if(at!==null&&at!==i){
      // Splitting again may renumber the blocks, so the wanted one is found by its place.
      const place=offset(i),before=value().length,moving=i>at
      settle()
      i=indexAt(place+(moving?value().length-before:0))
    }
    at=i
    entered=doc.blocks[i].src
    draw()
    focus(caret)
  }
  function leave(keepFocus) {
    if(at===null)return
    const i=at
    settle()
    draw()
    changed()
    if(keepFocus)root.querySelectorAll('.block-view')[Math.min(i,doc.blocks.length-1)]?.focus()
  }
  const spread=block=>{
    while((block.gap.match(/\r\n|\n|\r/g)||[]).length<2)block.gap+=eol
  }
  function blankLine(a,b) {
    if(b&&!(kind(a.src)==='list'&&kind(b.src)==='list'))spread(a)
  }
  function insert(i,src,caret) {
    const before=doc.blocks[i],block={src,gap:before.gap,fresh:true}
    const tight=kind(before.src)==='list'&&kind(src)==='list'
    before.gap=tight?eol:eol+eol
    doc.blocks.splice(i+1,0,block)
    at=i+1
    entered=''
    draw()
    focus(caret)
    changed()
  }
  function move(from,to) {
    if(from===to||to<0||to>=doc.blocks.length)return
    const editing=at!==null
    settle()
    snapshot()
    // The spacing stays where it is; only the words move.
    const texts=doc.blocks.map(block=>block.src)
    texts.splice(to,0,...texts.splice(from,1))
    doc.blocks.forEach((block,i)=>block.src=texts[i])
    for(let i=Math.min(from,to)-1;i<=Math.max(from,to);i++)if(doc.blocks[i])blankLine(doc.blocks[i],doc.blocks[i+1])
    doc=split(value())
    if(editing)edit(to)
    else{
      draw()
      root.querySelectorAll('.block-handle')[to]?.focus()
    }
    changed()
  }
  function undo(from,to) {
    if(!from.length)return
    const now=value(),typing=plain&&document.activeElement===area()
    let next=from.pop()
    while(next===now&&from.length)next=from.pop()
    to.push(now)
    const editing=at!==null
    at=null
    doc=split(next)
    burst=0
    draw()
    // Typing goes on where the words came back, so the next undo and redo are heard too.
    if(typing){
      const a=lf(now),b=lf(next)
      let same=0
      while(same<Math.min(a.length,b.length)&&a.at(-1-same)===b.at(-1-same))same++
      focus(b.length-same)
    }
    if(editing&&!plain){
      let place=0
      while(place<next.length&&next[place]===now[place])place++
      edit(indexAt(Math.min(place,next.length-1)))
    }
    changed()
  }
  function replace(src,caret) {
    const field=area()
    field.value=src
    doc.blocks[at].src=encode(src,entered)
    fit()
    focus(caret)
    changed()
  }
  function wrap(mark,tail=mark) {
    const field=area(),{selectionStart:from,selectionEnd:to,value:typed}=field
    const inside=typed.slice(from,to)
    snapshot()
    const next=typed.slice(0,from)+mark+inside+tail+typed.slice(to)
    if(mark==='['){
      // The address is what is left to type.
      replace(next,from+inside.length+3)
      field.setSelectionRange(from+inside.length+3,from+inside.length+3+'https://'.length)
    }else replace(next,from+mark.length+inside.length)
    if(mark!=='[')field.setSelectionRange(from+mark.length,from+mark.length+inside.length)
  }
  function choose(name) {
    if(at===null)return
    if(name==='picture'||name==='link')return pick(name)
    const prefix=CHOICES.find(c=>c[0]===name)[2]
    snapshot()
    if(name==='divider'){
      replace(prefix)
      return insert(at,'',0)
    }
    replace(prefix,name==='code'?4:name==='table'?2:prefix.length)
  }
  function pick(name) {
    const found=options.files?.(name)||[]
    const title=name==='picture'?'Picture from Files':'Link to a page'
    current=api
    dialog(title,found.length?`<div class="stack picker-list">${found.map(file=>button(h(file.name),'editor-insert',name+'|'+file.id,'menu-item')).join('')}</div>`:
      `<p class="dialog-hint">${name==='picture'?'There are no pictures in Files yet.':'There is no other page yet.'}</p>`,{form:false})
  }
  function insertFile(name,id) {
    if(at===null)return
    const file=options.files(name).find(f=>f.id===id)
    if(!file)return
    const words=file.name.replace(/[[\]\n]/g,'')
    snapshot()
    const typed=area().value.replace(/\/$/,'')
    replace(typed+(name==='picture'?`![${words}](mercury:file/${id})`:`[${words}](mercury:page/${id})`))
  }
  function enter(event,field) {
    const {selectionStart:from,selectionEnd:to,value:typed}=field
    const type=kind(typed)
    const before=typed.slice(0,from),after=typed.slice(to)
    if(/^\x60{3}[^\n\x60]*$/.test(typed)&&from===typed.length){
      event.preventDefault()
      snapshot()
      return replace(typed+'\n\n\x60\x60\x60',typed.length+1)
    }
    if(type==='code'){
      if(after||!/\n\x60{3,}[ \t]*$|\n~{3,}[ \t]*$/.test(typed))return
    }else if(type==='table'||type==='quote'){
      const done=!after&&/\n(> ?)?$/.test(before)
      if(!done)return
      event.preventDefault()
      snapshot()
      replace(before.replace(/\n(> ?)?$/,''))
      return insert(at,'',0)
    }
    event.preventDefault()
    snapshot()
    const marker=typed.match(MARKER)
    if(marker&&!typed.slice(marker[0].length).trim()){
      // Enter on an empty item ends the list.
      if(doc.blocks[at-1])spread(doc.blocks[at-1])
      return replace('',0)
    }
    let start=''
    if(marker&&from>=marker[0].length){
      const number=parseInt(marker[2],10)
      start=marker[1]+(Number.isNaN(number)?marker[2]:number+1+marker[2].at(-1))+marker[3]+(marker[4]?'[ ] ':'')
    }
    if(from===0&&typed){
      // A new empty block above; the words stay together below.
      doc.blocks.splice(at,0,{src:'',gap:eol+eol,fresh:true})
      at++
      draw()
      focus(0)
      return changed()
    }
    replace(before)
    insert(at,start+after,start.length)
  }
  function backspace(event,field) {
    if(field.selectionStart||field.selectionEnd)return
    const typed=field.value
    const marker=typed.match(MARKER)?.[0]||typed.match(/^(#{1,6} |> ?)/)?.[0]||''
    if(!at){
      if(!marker)return
      event.preventDefault()
      snapshot()
      return replace(typed.slice(marker.length),0)
    }
    event.preventDefault()
    snapshot()
    const previous=doc.blocks[at-1],block=doc.blocks[at]
    if(['code','table','divider','picture'].includes(kind(previous.src))&&typed)return edit(at-1)
    const caret=lf(previous.src).length
    previous.src+=typed.slice(marker.length).replaceAll('\n',eol)
    previous.gap=block.gap
    doc.blocks.splice(at,1)
    at--
    entered=previous.src
    draw()
    focus(caret)
    changed()
  }
  function keys(event) {
    const field=event.target,command=event.metaKey||event.ctrlKey,key=event.key.toLowerCase()
    // These belong to the page while it is being written, not to the window.
    if(command&&(['s','z'].includes(key)||(field.matches('.block-field')&&['b','i','k'].includes(key))))event.stopPropagation()
    if(command&&key==='s'){
      event.preventDefault()
      return options.save?.()
    }
    if(command&&key==='z'){
      event.preventDefault()
      return event.shiftKey?undo(future,past):undo(past,future)
    }
    if(field.matches('.block-view')&&event.key==='Enter'&&!event.target.closest('a,button')){
      event.preventDefault()
      return edit(+field.closest('.block').dataset.i)
    }
    if(field.matches('.block-handle')&&/^Arrow(Up|Down)$/.test(event.key)){
      event.preventDefault()
      const i=+field.closest('.block').dataset.i
      return move(i,i+(event.key==='ArrowUp'?-1:1))
    }
    if(!field.matches('.block-field')||event.isComposing)return
    if(command&&['b','i','k'].includes(key)){
      event.preventDefault()
      return key==='b'?wrap('**'):key==='i'?wrap('*'):wrap('[','](https://)')
    }
    if(event.altKey&&event.shiftKey&&/^Arrow(Up|Down)$/.test(event.key)){
      event.preventDefault()
      return move(at,at+(event.key==='ArrowUp'?-1:1))
    }
    if(command||event.altKey||event.shiftKey)return
    const {selectionStart:from,selectionEnd:to,value:typed}=field
    if(event.key==='Escape'){
      event.preventDefault()
      event.stopPropagation()
      return leave(true)
    }
    if(event.key==='Enter')return enter(event,field)
    if(event.key==='Backspace')return backspace(event,field)
    const still=from===to
    const up=event.key==='ArrowUp'&&!typed.slice(0,from).includes('\n')
    const left=event.key==='ArrowLeft'&&from===0
    const down=event.key==='ArrowDown'&&!typed.slice(to).includes('\n')
    const right=event.key==='ArrowRight'&&to===typed.length
    if(still&&(up||left)&&at>0){
      event.preventDefault()
      edit(at-1)
    }else if(still&&(down||right)&&at<doc.blocks.length-1){
      event.preventDefault()
      edit(at+1,0)
    }
  }
  root.addEventListener('keydown',keys)
  root.addEventListener('beforeinput',()=>{
    if(Date.now()-burst>800)snapshot()
    burst=Date.now()
  })
  root.addEventListener('input',event=>{
    const field=event.target
    if(field.matches('.page-source')){
      doc=split(encode(field.value,entered))
      return changed()
    }
    if(!field.matches('.block-field'))return
    doc.blocks[at].src=encode(field.value,entered)
    fit()
    changed()
    if(field.value==='/'){
      current=api
      menu(field,CHOICES.map(([name,label])=>row('',label,'editor-kind',name)).join(''),{width:220,label:'Add to the page'})
    }
  })
  root.addEventListener('paste',event=>{
    const field=event.target,html=event.clipboardData?.getData('text/html')
    if(!field.matches('textarea')||!html||!worthKeeping(html)||kind(field.value)==='code')return
    const markdown=fromHtml(html)
    if(!markdown)return
    event.preventDefault()
    snapshot()
    field.setRangeText(markdown,field.selectionStart,field.selectionEnd,'end')
    field.dispatchEvent(new Event('input',{bubbles:true}))
  })
  root.addEventListener('click',event=>{
    if(event.target.closest('a,[data-cmd]'))return
    if(event.target.closest('.block-add')){
      settle()
      snapshot()
      const last=doc.blocks.at(-1)
      if(!last.src){draw();return edit(doc.blocks.length-1)}
      at=doc.blocks.length-1
      return insert(at,'',0)
    }
    const view=event.target.closest('.block-view')
    if(view)edit(+view.closest('.block').dataset.i)
  })
  root.addEventListener('dragstart',event=>{
    const handle=event.target.closest('.block-handle')
    if(handle)event.dataTransfer.setData('text/x-block',handle.closest('.block').dataset.i)
  })
  root.addEventListener('dragover',event=>{
    if(event.target.closest('.block')&&event.dataTransfer.types.includes('text/x-block'))event.preventDefault()
  })
  root.addEventListener('drop',event=>{
    const block=event.target.closest('.block'),from=event.dataTransfer.getData('text/x-block')
    if(!block||from==='')return
    event.preventDefault()
    move(+from,+block.dataset.i)
  })
  root.addEventListener('focusin',()=>focused=true)
  const outside=event=>{
    if(!root.isConnected||root.contains(event.target)||event.target.closest?.('#popover,#dialog'))return
    focused=false
    if(!plain)leave()
  }
  document.addEventListener('pointerdown',outside)
  const api={
    element:root,value,choose,insertFile,
    undo:()=>undo(past,future),redo:()=>undo(future,past),can:name=>!!(name==='undo'?past:future).length,
    plain(){
      if(!plain)settle()
      plain=!plain
      entered=value()
      burst=0
      draw()
      return plain
    },
    /** The page was drawn around the editor again. */
    restore(){
      if(focused&&(plain||at!==null)&&document.activeElement===document.body){
        const field=area()
        focus(field.selectionStart,field.selectionEnd)
      }
    },
    destroy:()=>document.removeEventListener('pointerdown',outside)
  }
  draw()
  return api
}
on('editor-kind',name=>current?.choose(name))
on('editor-insert',value=>{
  const [name,id]=value.split('|')
  dismiss()
  current?.insertFile(name,id)
})
