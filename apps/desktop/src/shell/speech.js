// Dictation runs on this computer and needs a speech model. Nothing is downloaded unless the person asks.
import {speech} from '../mercury/audio.ts'
import {$,h,on,button,dialog,fail} from './ui.js'

const busy=model=>model.status==='downloading'||model.status==='verifying'
function row(model){
  const size=Math.round(model.bytes/1e6)+' MB'+(model.englishOnly?' · English only':'')
  const control=model.status==='installed'?'<span class="setting-value">Installed</span>':
    busy(model)?button('Stop','speech-stop',model.id,'quiet'):button('Download','speech-download',model.id,'btn',`aria-label="Download ${h(model.name)}"`)
  return `<div class="line"><div class="fill"><strong>${h(model.name)}</strong><small>${size}</small>
    ${busy(model)?`<progress aria-label="${h(model.name)}" value="${model.downloaded}" max="${model.bytes}"></progress>`:''}
    ${model.error?`<small class="danger">${h(model.error)}</small>`:''}</div>${control}</div>`
}
let timer
async function show(box){
  clearTimeout(timer)
  const models=await speech.models()
  if(!box.isConnected)return
  box.innerHTML=models.map(row).join('')
  if(models.some(busy))timer=setTimeout(()=>show(box).catch(fail),800)
}
export function speechSetup(){
  const form=dialog('Speech model',`<p class="dialog-hint">Dictation turns speech into text on this computer. Download one model once, then start dictating.</p>
    <div class="speech-models stack" aria-live="polite">Checking…</div>`,{form:false,width:460})
  show($('.speech-models',form)).catch(fail)
}
for(const [command,act] of [['speech-download',speech.download],['speech-stop',speech.stopDownload]])
  on(command,async id=>{
    await act(id)
    const box=$('#dialog[open] .speech-models')
    if(box)await show(box)
  })
