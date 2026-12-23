// What a person is offered when there is no model, and once when the first one is there.
import {s,action,agents,mine,draw} from './state.js'
import {$,h,on,button,select} from './ui.js'
import {describe} from './model-picker.js'

const BUILT_IN='Local tools'
const models=()=>(s.session.capabilities.models||[]).filter(name=>name!==BUILT_IN)
export const connectButton=()=>models().length?'':button('Connect a model','go','settings/plans','btn connect-model')

/** Asked once: whether the agents that are still on Local tools may think with a model. */
export function modelOffer(){
  const found=models()
  const waiting=agents().filter(a=>mine(a)&&a.model===BUILT_IN)
  // Setup asks about the model itself, so this waits until it is over.
  if(!found.length||!waiting.length||s.ws.member.modelOffer||!s.ws.personal.setup)return ''
  const model=found.includes(s.filters.offerModel)?s.filters.offerModel:found[0]
  return `<section class="request setup-card model-offer" aria-label="A model for your agents">
    <h3>${found.length>1?'Give your agents a model?':'Give your agents '+h(model)+'?'}</h3>
    <p>Still on Local tools: ${waiting.map(a=>h(a.name)).join(', ')}.</p>
    ${found.length>1?select('offer-model','Model',found,model):''}
    <p class="dialog-hint">${h(describe(model))} Agents you hire later get it too.</p>
    <div class="flex end">${button('No, leave them','model-offer',model+'|no','quiet')}${button('Yes, use it','model-offer',model+'|yes','primary')}</div></section>`
}
on('model-offer',key=>{
  const at=key.lastIndexOf('|')
  return action('models.offer',{model:key.slice(0,at),yes:key.slice(at+1)==='yes'})
})
document.addEventListener('change',event=>{
  if(!$('.model-offer')?.contains(event.target))return
  s.filters.offerModel=event.target.value
  draw()
})
