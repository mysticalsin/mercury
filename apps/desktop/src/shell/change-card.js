// The card of a change asked of Mercury. It pins the versions it was made from.
import {get} from './state.js'
import {h} from './ui.js'

export function changeCard(j){
  const card=j.leadCard
  const stale=Object.entries(card.pins||{}).some(([id,version])=>get(id)?.version!==version)
  const said=card.said?`<p class="prewrap" dir="auto">${h(card.said)}</p>`:''
  const extra=stale?'<p role="status">Something changed since this card was made. Nothing was changed. Say what you want now.</p>':said
  return {stale,extra,operation:'Change',verdict:card.button,text:card.text,locked:true,redirect:true}
}
