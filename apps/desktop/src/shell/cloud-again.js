// The notes folder says cloud models are allowed and this Mac has no yes for it. The person is asked
// once, and until they answer only models on this computer run.
import {api} from './api.js'
import {s} from './state.js'
import {$,button,dialog,dismiss,on} from './ui.js'

let asked
export async function askCloudAgain(){
  // Setup comes first. Its window is not replaced.
  if(!s.ws?.personal.setup)return
  const privacy=await api('privacy').catch(()=>null)
  if(!privacy?.askAgain||$('#dialog[open]'))return
  asked=privacy
  dialog('Allow cloud models again?',`
    <p class="dialog-hint">This notes folder says cloud models are allowed. A folder can be shared or synced, so Mercury now also needs your yes on this Mac.</p>
    <p class="dialog-hint">Until you answer, only models on this computer are used and nothing is sent.</p>
    <footer class="form-end">${button('Keep on this computer','cloud-again','on_device_only','quiet')}${button('Allow cloud models','cloud-again','cloud_enabled','primary')}</footer>`,{form:false})
}
on('cloud-again',async modelMode=>{
  await api('privacy',{...asked,modelMode})
  dismiss()
  // Mercury mind shows this setting too.
  window.dispatchEvent(new Event('mercury-privacy-chosen'))
})
// Another folder was opened in Mercury mind.
window.addEventListener('mercury-folder-opened',()=>askCloudAgain())
