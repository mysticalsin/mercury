// "Tidy folders": moves notes whose file is not in the directory of their folder.
import {s,draw,afterDraw} from './state.js'
import {api} from './api.js'
import {button,dialog,h,on} from './ui.js'
import {setting} from './settings-ui.js'

const notes=n=>n+(n===1?' note':' notes')
const here=()=>s.page==='settings'&&s.id==='devices'
let plan,result,loading

async function load(){
  loading=true
  try{plan=await api('tidy')}
  catch{plan={moves:[],skipped:[]}}
  finally{loading=false}
  if(here())draw()
}
afterDraw(()=>{
  if(!here()){plan=result=undefined;return}
  if(!plan&&!loading)load()
})

// Only shown when there is something to move, or right after a move so that it can be undone.
export function tidySetting(){
  const count=plan?.moves.length
  if(result?.moved.length&&plan?.canUndo)return setting('Tidy folders',`Moved ${notes(result.moved.length)}.`,
    `<div class="flex">${button('Details','tidy-result','','quiet')}${button('Undo','tidy-undo','','btn')}</div>`,'','Folder')
  if(!count)return ''
  return setting('Tidy folders',`${notes(count)} ${count===1?'is not in its':'are not in their'} folder on disk.`,
    button('Review…','tidy-review','','btn'),'','Folder')
}

const skipped=list=>list.length?`<h3>Skipped</h3><ul class="tidy-list">${list.map(item=>
  `<li><span>${h(item.path)}</span><small>${h(item.reason)}</small></li>`).join('')}</ul>`:''
const places=moves=>`<ul class="tidy-list">${moves.map(move=>
  `<li><span>${h(move.from)}</span><small>to ${h(move.to)}</small></li>`).join('')}</ul>`
const footer=action=>`<footer class="flex wrap"><div class="fill"></div>${button('Close','dismiss','','quiet')}${action}</footer>`
const show=(title,body,action='')=>dialog(title,body+footer(action),{form:false,width:560,cls:'tidy-dialog',showClose:false})

on('tidy-review',()=>show('Tidy folders',
  `<p>${notes(plan.moves.length)} will move. Nothing is overwritten, and links keep working. Other apps that point at these files will need the new place.</p>`+
  places(plan.moves)+skipped(plan.skipped),button('Move files','tidy-move','','primary')))

function report(title,done){
  show(title,`<p role="status">${notes(done.moved.length)} moved.</p>`+places(done.moved)+skipped(done.skipped),
    title==='Notes moved'&&done.moved.length?button('Undo','tidy-undo','','btn'):'')
}
on('tidy-result',()=>report('Notes moved',result))
on('tidy-move',async(_,el)=>{
  el.disabled=true
  result=await api('tidy',{moves:plan.moves})
  report('Notes moved',result)
  await load()
})
on('tidy-undo',async(_,el)=>{
  el.disabled=true
  const done=await api('tidy/undo',{})
  result=undefined
  report('Moved back',done)
  await load()
})
