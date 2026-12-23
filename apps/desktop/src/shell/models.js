import {s} from './state.js'
import {api} from './api.js'

// Asks the server to look for models again. One may have been started or chosen since the last time.
export async function findModels(){
  const found=await api('models')
  if(Array.isArray(found.models))s.session.capabilities.models=found.models
  s.session.capabilities.onDevice=found.onDevice||[]
  return found
}

// The notes part changes which models may answer.
window.addEventListener('models-changed',()=>{findModels().catch(()=>{})})
