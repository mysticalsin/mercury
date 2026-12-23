// The card of a change asked of Mercury. It pins the versions it was made from.
import {get} from './state.js'
import {h} from './ui.js'

export function changeCard(j){
  const card=j.leadCard
  const stale=Object.entries(card.pins||{}).some(([id,version])=>get(id)?.version!==version)
  const said=card.said?`<p class="prewrap" dir="auto">${h(card.said)}</p>`:''
  const extra=stale?'<p role="status">Something changed since this card was made. Nothing was changed. Say what you want now.</p>':said
  // A memory to forget is read from the Brain as it is now. The request keeps no copy of it.
  const forgotten=(card.forgets||[]).map(get).filter(Boolean).map(m=>`Memory to forget · ${m.title}\n${m.text}`)
  const verdict=card.forgets?.length?card.button+'…':card.button
  return {stale,extra,operation:'Change',verdict,text:[...forgotten,card.text].join('\n'),locked:true,redirect:true}
}
