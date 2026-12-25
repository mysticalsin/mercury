// The notes folder says cloud models are allowed and this Mac has no yes for it. The person is asked
// once, and until they answer only models on this computer run.
import {api} from './api.js'
import {s} from './state.js'
import {onServer} from '../place.ts'
import {$,button,dialog,dismiss,on} from './ui.js'

export async function askCloudAgain(){
  // Setup comes first. Its window is not replaced.
  if(!s.ws?.personal.setup)return
  const privacy=await api('privacy').catch(()=>null)
  if(!privacy?.askAgain||$('#dialog[open]'))return
  dialog('Allow cloud models again?',`
    <p class="dialog-hint">This notes folder says cloud models are allowed. A folder can be shared or synced, so Mercury now also needs your yes on this ${onServer()?'server':'Mac'}.</p>
    <p class="dialog-hint">Until you answer, only models on this ${onServer()?'server':'computer'} are used and nothing is sent.</p>
    <footer class="form-end">${button('Keep on this '+(onServer()?'server':'computer'),'cloud-again','on_device_only','quiet')}${button('Allow cloud models','cloud-again','cloud_enabled','primary')}</footer>`,{form:false})
}
on('cloud-again',async modelMode=>{
  // Only the answer: what else was read a while ago may have changed since.
  await api('privacy',{modelMode})
  dismiss()
  // Mercury mind shows this setting too.
  window.dispatchEvent(new Event('mercury-privacy-chosen'))
})
// Another folder was opened in Mercury mind.
window.addEventListener('mercury-folder-opened',()=>askCloudAgain())
