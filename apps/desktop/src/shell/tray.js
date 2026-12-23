// Several requests that wait at once, together above the message box. Equal requests from one agent
// are one row, and one answer covers them. A row is answered here only when it is shown whole.
import {action,get,waiting,needsAction} from './state.js'
import {on,h,button,rev,toast,announce} from './ui.js'
import {review} from './change-review.js'
import {proposed} from './appcall.js'

const approvals=()=>waiting().filter(j=>j.status==='waiting'&&j.wait==='approval')
const same=j=>j.modelCall?JSON.stringify([j.agent,j.modelCall.to,j.proposal.tool,j.proposal.text]):j.id
const identity=list=>list.map(j=>j.id+'|'+j.version).join(',')
const whole=j=>!!j.modelCall&&!j.proposal.secret&&!review(j)&&!j.roomRequest&&j.proposal.tool!=='forget'&&
  j.proposal.text.length<=600&&j.proposal.text.split('\n').length<=10

function row(list) {
  const [j]=list,c=j.proposal,n=list.length,open=whole(j)
  return `<section class="tray-row" aria-label="${h(j.agentName)} · ${h(c?.name||j.question)}">
    <div class="line"><strong>${h(j.agentName)} · ${h(c?.name||j.question)}</strong>${n>1?`<span class="pill">${n} times</span>`:''}</div>
    ${open?(c.view?proposed(c.view,c.text):`<pre dir="auto">${h(c.text)}</pre>`)+(c.note?`<small>${h(c.note)}</small>`:''):''}
    <div class="flex end wrap">${button('Decline','tray-deny',identity(list),'quiet')}
      ${open?button(h(c.verb||'Allow once')+(n>1?` (${n} times)`:''),'tray-allow',identity(list),'btn'):button('Review','job',j.id,'btn')}</div>
  </section>`
}
export function tray() {
  const list=approvals()
  if(list.length<2)return ''
  const found=new Map()
  for(const j of list)found.set(same(j),[...(found.get(same(j))||[]),j])
  const groups=[...found.values()]
  const easy=groups.filter(group=>group[0].proposal?.bulk&&whole(group[0])).flat()
  return `<aside class="tray" aria-label="Waiting requests" data-scroll="tray">
    <div class="line"><strong>${list.length} requests wait for you</strong><div class="flex">
      ${button('Decline all','tray-deny',identity(list),'quiet')}
      ${easy.length?button(easy.length===list.length?'Allow all':`Allow ${easy.length} of ${list.length}`,'tray-allow',identity(easy),'btn'):''}
    </div></div>${groups.map(row).join('')}</aside>`
}
// Only what was on screen is answered: a request that changed since waits for another look.
async function answer(choice,key,el) {
  el.disabled=true
  let done=0,changed=0
  for(const one of key.split(',')){
    const [id,version]=one.split('|'),job=get(id)
    if(job?.status!=='waiting'||job.version!==Number(version)||!needsAction(job)){changed++;continue}
    await action('job.respond',{...rev(job),choice})
    done++
  }
  if(changed)toast('Some requests changed. Review them again.',true)
  if(done){
    announce((choice==='deny'?'Declined ':'Allowed ')+done)
    if(choice!=='deny')document.dispatchEvent(new CustomEvent('sent'))
  }
}
on('tray-allow',(key,el)=>answer('approve',key,el))
on('tray-deny',(key,el)=>answer('deny',key,el))
