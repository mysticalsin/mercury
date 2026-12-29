import {s,draw} from './state.js'
import {api} from './api.js'

// Asks the server to look for models again. One may have been started or chosen since the last time.
export async function findModels(){
  const found=await api('models')
  if(Array.isArray(found.models))s.session.capabilities.models=found.models
  if(found.offers)s.session.capabilities.offers=found.offers
  s.session.capabilities.onDevice=found.onDevice||[]
  return found
}
// Once for each workspace: a page that lists the models asks, since the first answer may hold none.
let looked=false
window.addEventListener('workspace-changing',()=>{looked=false})
export function lookOnce(){
  if(looked)return
  looked=true
  findModels().then(draw).catch(()=>{})
}
// What plans last said about their limits. Cheap: no program is started and nothing is asked.
export async function findLimits(){
  const found=await api('models/limits')
  if(!found?.offers||JSON.stringify(found.offers)===JSON.stringify(s.session.capabilities.offers))return
  s.session.capabilities.offers=found.offers
  draw()
}

// The notes part changes which models may answer.
window.addEventListener('models-changed',()=>{findModels().catch(()=>{})})
// A run on a plan is when its program says how much is left.
document.addEventListener('job-state',event=>{
  if(s.session?.capabilities.offers?.[event.detail.model]?.payer==='plan')findLimits().catch(()=>{})
})
