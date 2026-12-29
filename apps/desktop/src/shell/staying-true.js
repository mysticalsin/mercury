// Staying true: two lines that disagree or say the same, and the questions "Still true?" in Needs
// you. Which of two values is right is always the person's choice.
import {action,get} from './state.js'
import {icon} from './icons.js'
import {on,h,button,date,dialog,dismiss,toast,fire} from './ui.js'

const places={knowledge:'Brain',note:'Note',meeting:'Meeting'}

/** One side of a pair: the words, where they stand and when they were said. */
function side(line,store,source,title,said){
  return `<section class="card stack"><q>${h(line)}</q>
    <small>${h(places[store]||'')} · ${button(h(title),'line-source',store+'|'+source,'link',`aria-label="Open the source: ${h(title)}"`)} · ${h(date(said))}</small></section>`
}
on('line-source',key=>{
  const [store,source]=key.split('|')
  dismiss()
  if(store==='knowledge')return fire('knowledge',source)
  return fire('go','mind/'+(store==='note'?'notes':'meetings')+'/open:'+encodeURIComponent(source))
})

/** The pairs a records list shows, each with the choice that is the person's to make. */
export function pairs(disagreements=[],twice=[]){
  const shown=c=>side(c.text,c.store,c.source,c.title,c.statedOn)
  const disagree=disagreements.map(({a,b})=>`<div class="stack">${shown(a)}${shown(b)}
    <span class="flex wrap">${button('The first is right','claims-choose',a.id+'|'+b.id+'|a','btn')}
    ${button('The second is right','claims-choose',a.id+'|'+b.id+'|b','btn')}
    ${button('Both are right','claims-choose',a.id+'|'+b.id+'|both','quiet')}</span></div>`).join('')
  const same=twice.map(({a,b})=>`<div class="stack">${shown(a)}
    <small>Also in ${h(b.title)}.</small>
    <span class="flex wrap">${button('Join','claims-join',a.id+'|'+b.id+'|1','btn')}
    ${button('Not the same','claims-join',a.id+'|'+b.id+'|','quiet')}</span></div>`).join('')
  return (disagree?`<section class="brain-slot"><h3>These two disagree</h3>${disagree}</section>`:'')+
    (same?`<section class="brain-slot"><h3>Said twice</h3>${same}</section>`:'')
}

export function stillTicket(card){
  const disagree=card.about==='disagree'
  return button(`${icon('CircleHelp',20)}<span class="fill"><strong>${disagree?'These two disagree':'Still true?'}</strong>
    <span class="clip">${h(card.title)}</span></span>${icon('ChevronRight',14)}`,'still-true',card.id,'ticket')
}
on('still-true',id=>{
  const card=get(id)
  if(!card)return toast('This was already answered, or its source changed.')
  const first=side(card.title,card.store,card.source,card.from,card.said)
  if(card.about!=='disagree'){
    return dialog('Still true?',`${first}
      <small>No keeps the line under Replaced. Nothing in the source is changed.</small>
      <footer class="form-end">${button('Ask me later','still-answer',id+'|later','quiet')}
      ${button('No','still-answer',id+'|no','btn')}${button('Yes','still-answer',id+'|yes','primary')}</footer>`,{form:false,width:520})
  }
  const other=card.other
  dialog('These two disagree',`${first}${side(other.title,other.store,other.source,other.from,other.said)}
    <small>The one you do not choose is kept under Replaced. Nothing in the sources is changed.</small>
    <footer class="form-end">${button('Both are right','still-answer',id+'|both','quiet')}
    ${button('The first is right','still-answer',id+'|a','btn')}${button('The second is right','still-answer',id+'|b','btn')}</footer>`,{form:false,width:520})
})
on('still-answer',async(key,el)=>{
  const [id,choice]=key.split('|')
  el.disabled=true
  try{
    await action('still.answer',{id,choice})
    dismiss()
  }finally{el.disabled=false}
})
