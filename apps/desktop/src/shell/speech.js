// Dictation runs on this computer and needs a speech model. Nothing is downloaded unless the person asks.
import {speech} from '../mercury/audio.ts'
import {$,h,on,button,dialog,fail} from './ui.js'

const busy=model=>model.status==='downloading'||model.status==='verifying'
function row(model){
  const size=Math.round(model.bytes/1e6)+' MB'+(model.englishOnly?' · English only':'')+(model.bundled&&model.status!=='installed'?' · included in the app, no download':'')
  // A downloaded TinyASR pack is preferred when no model is chosen. Deleting it returns dictation to Whisper.
  const control=model.status==='installed'?(model.id.startsWith('tinyasr-')?`<span class="setting-value">Installed</span> ${button('Delete','speech-delete',model.id,'quiet',`aria-label="Delete ${h(model.name)}"`)}`:'<span class="setting-value">Installed</span>'):
    busy(model)?button('Stop','speech-stop',model.id,'quiet'):model.bundled?button('Use','speech-download',model.id,'btn',`aria-label="Use ${h(model.name)}, included in the app"`):button('Download','speech-download',model.id,'btn',`aria-label="Download ${h(model.name)}"`)
  return `<div class="line"><div class="fill"><strong>${h(model.name)}</strong><small>${size}</small>
    ${busy(model)?`<progress aria-label="${h(model.name)}" value="${model.downloaded}" max="${model.bytes}"></progress>`:''}
    ${model.error?`<small class="danger">${h(model.error)}</small>`:''}</div>${control}</div>`
}
let timer
// Whether the person opened or closed the TinyASR packs. Kept while the dialog refreshes a download.
let packsOpen
async function show(box){
  clearTimeout(timer)
  const models=await speech.models()
  if(!box.isConnected)return
  // Whisper first, as before. The TinyASR language packs fold away, unless one is installed, downloading or failed.
  const packs=models.filter(model=>model.id.startsWith('tinyasr-'))
  const open=packsOpen??packs.some(model=>model.status!=='available')
  box.innerHTML=models.filter(model=>!model.id.startsWith('tinyasr-')).map(row).join('')+(packs.length?`<details class="speech-packs"${open?' open':''}>
    <summary>TinyASR language packs (${packs.length})</summary>${packs.map(row).join('')}</details>`:'')
  if(models.some(busy))timer=setTimeout(()=>show(box).catch(fail),800)
}
export function speechSetup(){
  const form=dialog('Speech model',`<p class="dialog-hint">Dictation turns speech into text on this computer. Choose one model once, then start dictating. A model included in the app needs no download. When no model is chosen, a downloaded TinyASR pack is used for the languages it knows. Delete the pack to use Whisper again.</p>
    <div class="speech-models stack" aria-live="polite">Checking…</div>`,{form:false,width:460})
  packsOpen=undefined
  form.addEventListener('toggle',event=>{if(event.target.matches?.('.speech-packs'))packsOpen=event.target.open},true)
  show($('.speech-models',form)).catch(fail)
}
for(const [command,act] of [['speech-download',speech.download],['speech-stop',speech.stopDownload],['speech-delete',speech.deleteModel]])
  on(command,async id=>{
    await act(id)
    const box=$('#dialog[open] .speech-models')
    if(box)await show(box)
  })
