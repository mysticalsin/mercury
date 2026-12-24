import {s} from './state.js'
import {outside} from './native-host.js'
import {$,on,h,dialog,footer,button} from './ui.js'
import {block,setting,toggle,open,change} from './settings-ui.js'
import {offered} from '../place.ts'

const symbols={Control:'⌃',Alt:'⌥',Meta:'⌘',Shift:'⇧'}
export const describeKey=key=>key.split('+').map(k=>symbols[k]||k).join(' ')
const defaultKey='Alt+Space'
const defaultAsk='Meta+Shift+Space'
/** Opens the quick-ask window of the Mac app, or nothing when it is switched off. */
export const askKey=p=>p.askShortcut===false?null:p.askKey||defaultAsk
const defaultRecord='Control+Alt+R'
const defaultCapture='Control+Alt+C'
/** Starts and stops a recording from any app, or nothing where Mercury cannot record by itself. */
export const recordKey=p=>!outside||!offered('dictation')||p.recordShortcut===false?null:p.recordKey||defaultRecord
/** Opens quick capture in the Mac app, or nothing when it is switched off. */
export const captureKey=p=>p.captureShortcut===false?null:p.captureKey||defaultCapture
const defaults={notchKey:defaultKey,askKey:defaultAsk,recordKey:defaultRecord,captureKey:defaultCapture}
const names={notchKey:'Open the notch',askKey:'Ask Mercury',recordKey:'Record a meeting',captureKey:'Quick capture'}
const others={askKey:' aria-label="Change the Ask Mercury shortcut"',recordKey:' aria-label="Change the recording shortcut"',
  captureKey:' aria-label="Change the quick capture shortcut"'}
// The first keeps the plain name it has in a browser, where it is the only one.
const changeKey=key=>button('Change','key-change',key,'quiet',`data-focus="change-${key}"`+(others[key]||''))
const notWorking=key=>s.taken?.includes(key)?' <small class="danger">Not working: macOS or another app uses it.</small>':''
function keyName(event){
  const key=event.code==='Space'?'Space':/^[a-z0-9]$/i.test(event.key)?event.key.toUpperCase():
    event.altKey && /^(Key[A-Z]|Digit[0-9])$/.test(event.code)?event.code.at(-1):''
  if(!key||event.isComposing||event.getModifierState('AltGraph'))return ''
  const mods=[event.ctrlKey&&'Control',event.altKey&&'Alt',event.metaKey&&'Meta'].filter(Boolean)
  return mods.length?[...mods,...(event.shiftKey?['Shift']:[]),key].join('+'):''
}
export function matchesNotch(event,p){
  return p.notchShortcut && !event.repeat && keyName(event)===p.notchKey
}
export function shortcutSettings(){
  const p=s.ws.personal
  const key=describeKey(p.notchKey)
  return block('Shortcuts',
    setting('Keyboard shortcuts','Get around without a mouse.',open('View','shortcuts'))+
    (offered('notch')?setting('Open the notch',p.notch?outside&&p.notchPlace!=='Window'?'Works in every app.':'Works while this window has focus.':'Turn on the notch in Settings to use this shortcut.',
      `<div class="flex key-settings">
        <kbd>${h(key)}</kbd>${notWorking(p.notchKey)}${changeKey('notchKey')}
        ${p.notchKey!==defaultKey?open('Use default','key-default','notchKey'):''}
        ${toggle('notchShortcut','Notch shortcut')}</div>`):'')+
    (outside&&offered('dictation')?recordKeySetting(p):'')+
    (outside?askKeySetting(p)+captureKeySetting(p):offered('talk')?
      setting('Talk to Mercury','Global shortcuts and voice control require the Mac app.',open('Mercury','go','settings/mercury',true)):''))
}
const recordKeySetting=p=>setting('Record a meeting','Starts a recording after asking whether everyone knows, or stops the one under way. Works in every app.',
  `<div class="flex key-settings">
    <kbd>${h(describeKey(p.recordKey||defaultRecord))}</kbd>${notWorking(recordKey(p))}${changeKey('recordKey')}
    ${p.recordKey&&p.recordKey!==defaultRecord?open('Use default','key-default','recordKey'):''}
    ${button('<i></i>','setting','personal|recordShortcut|'+(p.recordShortcut===false),'switch',`role="switch" data-focus="switch-recordShortcut" aria-label="Recording shortcut" aria-checked="${p.recordShortcut!==false}"`)}</div>`)
/** One key, shown with the shortcuts and with the settings for talking. */
export const askKeySetting=p=>setting('Ask Mercury','Opens a small window over the app you are using, to type or to talk. During a conversation, press it again to send.',
  `<div class="flex key-settings">
    <kbd>${h(describeKey(p.askKey||defaultAsk))}</kbd>${notWorking(askKey(p))}${changeKey('askKey')}
    ${p.askKey&&p.askKey!==defaultAsk?open('Use default','key-default','askKey'):''}
    ${button('<i></i>','setting','personal|askShortcut|'+(p.askShortcut===false),'switch',`role="switch" data-focus="switch-askShortcut" aria-label="Ask Mercury shortcut" aria-checked="${p.askShortcut!==false}"`)}</div>`)
const captureKeySetting=p=>setting('Quick capture','Opens a small window to keep words, a link, a picture or a file.',
  `<div class="flex key-settings">
    <kbd>${h(describeKey(p.captureKey||defaultCapture))}</kbd>${notWorking(captureKey(p))}${changeKey('captureKey')}
    ${p.captureKey&&p.captureKey!==defaultCapture?open('Use default','key-default','captureKey'):''}
    ${button('<i></i>','setting','personal|captureShortcut|'+(p.captureShortcut===false),'switch',`role="switch" data-focus="switch-captureShortcut" aria-label="Quick capture shortcut" aria-checked="${p.captureShortcut!==false}"`)}</div>`)
on('key-default',name=>change('personal',{[name]:defaults[name]}))
on('key-change',name=>{
  const previous=s.ws.personal[name]
  let next=''
  const form=dialog(names[name],`<p class="dialog-hint">Hold Control, Option (Alt) or Command and press a letter, number or Space. Press Esc to cancel.</p>
    <div class="record-key" role="status" tabindex="0" autofocus>Press the new keys</div>
    <small>${outside?'Some keys belong to macOS or another app. Choose another combination if nothing appears.':'Some keys are reserved by your browser or system. Choose another combination if nothing appears. This shortcut only works in this window.'}</small>
    ${footer('Save shortcut')}`,{
    submit:()=>next?change('personal',{[name]:next},{[name]:previous}):false
  })
  const save=$('[type=submit]',form),display=$('.record-key',form)
  save.disabled=true
  form.addEventListener('keydown',event=>{
    if(event.key==='Escape'||event.key==='Tab'||(event.key==='Enter'&&!event.metaKey&&!event.ctrlKey)||
        (event.target.matches('button')&&event.code==='Space'&&!event.ctrlKey&&!event.metaKey&&!event.altKey))return
    event.preventDefault()
    event.stopPropagation()
    if(event.repeat||Object.hasOwn(symbols,event.key))return
    next=keyName(event)
    if(/^(Control|Meta)\+[JKN1-9]$/.test(next)){
      display.textContent='This key already opens a workspace command.'
      next=''
    }else display.textContent=next?describeKey(next):'Use a modifier with a letter, number or Space.'
    save.disabled=!next
  })
})
on('shortcuts',()=>{
  const p=s.ws.personal
  const keys=[
    ['Search or ask Mercury','⌘ K'],['Quick capture','⌘ N'],['Hire an agent','⌘ J'],['Mercury','⌘ 1'],['Specialists in sidebar order','⌘ 2 – 9'],
    ['Hide or show sidebar','⌘ \\'],['Settings','⌘ ,'],['Shortcuts','⌘ /'],
    ...(outside?[['Ask Mercury from any app',askKey(p)?describeKey(askKey(p)):'Off',askKey(p)],
      ['Quick capture from any app',captureKey(p)?describeKey(captureKey(p)):'Off',captureKey(p)]]:[]),
    ...(outside&&offered('dictation')?[['Record a meeting from any app',recordKey(p)?describeKey(recordKey(p)):'Off',recordKey(p)]]:[]),
    ...(offered('notch')?[['Notch',p.notchShortcut&&p.notch?describeKey(p.notchKey):'Off',p.notchShortcut&&p.notch?p.notchKey:'']]:[]),
    ['Send',p.send==='Enter'?'Enter':'⌘ Enter'],['New line','⇧ Enter'],['Confirm a focused proposal','⌘ Enter'],
    ['Decline a focused request','Esc'],['Conversation menu','⇧ F10'],['Close','Esc']
  ]
  dialog('Keyboard shortcuts',`<div class="stack">${keys.map(([label,key,system])=>`<div class="line">${h(label)}<span><kbd>${h(key)}</kbd>${notWorking(system)}</span></div>`).join('')}</div>
    <small>Use Ctrl for ⌘ outside macOS. Some shortcuts are reserved by browsers.</small>`,{form:false})
})
