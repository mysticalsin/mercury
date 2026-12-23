// What a chat says about the model behind it: how much of a plan is left, and why a run stopped.
// Only what the provider's own program reported is shown. Nothing here is estimated.
import {s,get,mine} from './state.js'
import {h,button,on,date,clock,toast} from './ui.js'

export const offers=()=>s.session?.capabilities.offers||{}
export const when=ms=>date(ms)+', '+clock(ms)
const limitName=name=>name==='five_hour'?'5-hour limit':name.startsWith('seven_day')?'Weekly limit':'Plan limit'
// A report that named no time of return is believed for an hour, as the server does.
const current=label=>(offers()[label]?.windows||[]).filter(w=>
  w.resets_at?w.resets_at*1000>Date.now():!w.seen||w.seen*1000>Date.now()-3600000)

// When a used-up plan comes back. Nothing when it is not used up, or the program gave no time.
export function outUntil(label){
  const times=current(label).filter(w=>w.out&&w.resets_at).map(w=>w.resets_at*1000)
  return times.length?Math.max(...times):null
}
export function limitLines(label){
  return current(label).map(w=>{
    const parts=[
      w.out?'used up':w.used==null?'':Math.round((1-w.used)*100)+'% left',
      w.resets_at?'returns '+when(w.resets_at*1000):''
    ].filter(Boolean)
    return parts.length?limitName(w.name)+': '+parts.join(', '):''
  }).filter(Boolean)
}
export function ring(label){
  const known=current(label).filter(w=>w.out||w.used!=null).map(w=>w.out?0:1-w.used)
  if(!known.length)return ''
  const left=Math.min(...known)
  const tone=left<.2?' low':left<.5?' mid':''
  return `<svg class="plan-ring${tone}" viewBox="0 0 16 16" role="img" aria-label="${h(limitLines(label).join('. '))}">
    <circle cx="8" cy="8" r="6" pathLength="100"></circle>
    <circle class="left" cx="8" cy="8" r="6" pathLength="100" stroke-dasharray="${Math.round(left*100)} 100" transform="rotate(-90 8 8)"></circle></svg>`
}

// Said above the message box, so nobody writes a message that cannot run.
export function usedUpNote(label,thread){
  const back=outUntil(label)
  return back?`<p class="stop-again" role="status">${h(label)} is used up until ${h(when(back))}. ${button('Choose another model','model','thread|'+thread,'quiet')}</p>`:''
}
const titles={limit:'Plan limit reached',busy:'Too many requests',key:'Key not accepted',signedOut:'Signed out'}
// One card for a run that its model stopped. Mercury never moves to another model by itself.
export function stopCard(j){
  const {why,resetsAt,command,repeat,window:name}=j.blocked
  // A step of a workflow is retried from the lead's receipt.
  const again=mine(j)&&!j.replacedBy&&!j.parentJob?button('Try again','retry-job',j.id,'btn'):''
  if(repeat&&j.schedule)return `<p class="stop-again">Stopped again. ${h(titles[why])}. ${again}</p>`
  const next={
    limit:resetsAt?'It returns '+when(resetsAt)+'.':'The program did not say when it returns.',
    busy:'Wait a moment, then try again.',
    key:'Replace the key under Models and keys, or choose another model.',
    signedOut:'Type this in Terminal, then try again.'
  }[why]
  // A schedule's own model wins over the chat's, so it is changed in the schedule.
  const planned=j.schedule&&get(j.schedule)?.model
  const choose=planned?button('Choose another model','schedule-edit',j.schedule,'btn'):
    button('Choose another model','model','thread|'+j.thread,'btn')
  return `<div class="card stop-card" role="group" aria-label="${h(titles[why])}">
    <h4>${h(titles[why])}</h4>
    ${why==='limit'&&name?`<small>${h(limitName(name))}</small>`:''}
    <p>${h(j.result)}</p>
    <p>${h(next)}</p>
    ${command?`<div class="flex command-line"><code>${h(command)}</code>${button('Copy','copy-command',command,'quiet')}</div>`:''}
    <div class="flex wrap">${again}${mine(j)?choose:''}</div>
  </div>`
}
on('copy-command',async command=>{
  await navigator.clipboard.writeText(command)
  toast('Copied')
})
