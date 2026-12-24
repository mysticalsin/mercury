// What a decision card adds: what yes and no do, what speaks for and against with who said it, and
// the ways to put it off, to ask other agents and to let this agent decide next time.
import {action,get,needsAction} from './state.js'
import {on,fire,h,button,dialog,field,footer,dismiss} from './ui.js'

const MANY={discount:'discounts',contract:'contracts'}
const upTo=may=>may.unit==='%'?may.limit+'%':may.limit+' '+may.unit
const joined=names=>names.map(h).join(' and ')
const views=(list,stance,title)=>list.filter(v=>v.stance===stance).map(v=>
  `<p><strong>${title}</strong> · ${h(v.who)}: ${h(v.text)}</p>`).join('')

/** `card` is the run or the colleague's decision; `later` says whether it can be put off. */
export function weighed(card,later){
  const w=card.weigh
  if(!w)return ''
  const agent=card.agentName
  return `<div class="weigh">
    <small>With yes, this is done exactly as shown. With no, nothing is done and the run ends.${
      later?' With not now, nothing is done and it waits for you.':''}</small>
    ${w.words?`<p>${h(agent)}, who asks: ${h(w.words)}</p>`:''}
    ${views(w.views,'for','For')}${views(w.views,'against','Against')}${views(w.views,'unclear','Said')}
    ${w.waiting.length?`<p role="status">Waiting for ${joined(w.waiting)}.</p>`:''}
    ${w.suggestion?`<p><strong>${h(w.suggestion)}</strong></p>`:''}
    <div class="flex wrap">
      ${later?button('Not now','weigh-later',card.id,'btn'):''}
      ${w.ask.length?button('Ask them','weigh-ask',card.id,'btn')+`<small>${joined(w.ask)}</small>`:''}
      ${w.may?button(h(`Let ${w.may.name} decide ${MANY[w.may.of]||w.may.of} next time, up to ${upTo(w.may)}`),'weigh-rule',card.id,'link'):''}
    </div></div>`
}
export const weighedRequest=j=>weighed(j,needsAction(j))

on('weigh-later',async id=>{
  await fire('needs-mark',id+'|tomorrow')
  dismiss()
})
on('weigh-ask',async(id,el)=>{
  const card=get(id)
  if(!card||el.disabled)return
  el.disabled=true
  const run=card.kind==='decision'?{id:card.job,version:card.jobVersion}:{id:card.id,version:card.version}
  try{await action('decision.ask',run)}finally{el.disabled=false}
})
on('weigh-rule',id=>{
  const may=get(id)?.weigh?.may
  if(!may)return
  dialog('Decide this next time',`<p class="dialog-hint">${h(may.name)} may then go ahead with ${h(MANY[may.of]||may.of)}
      up to this limit without asking. A rule with the same limit is replaced. This card still waits for your yes or no.</p>
    ${field('limit',`Up to, in ${may.unit==='%'?'percent':may.unit}`,may.limit,'type="number" min="0" step="any" required autofocus')}
    ${footer('Add rule')}`,{submit:v=>action('decide.rule',
      {of:may.of,limit:Number(v.limit),unit:may.unit,person:'',agent:may.agent,backup:''})})
})
