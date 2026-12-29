// Talking with Mercury: the strip that shows a conversation, and its settings. The app hears, speaks
// and decides what is sent. A window only shows where it stands and passes on what is pressed.
import {can,view,showMain} from '../native.ts'
import {floats,outside} from './native-host.js'
import {api} from './api.js'
import {s,lead,mainThread,afterDraw,draw,navigate} from './state.js'
import {$,on,fire,guard,h,button,dialog,dismiss,announce} from './ui.js'
import {block,setting,open,muted,toggle,range,choicesPref,selectPref} from './settings-ui.js'
import {askKeySetting} from './shortcuts.js'
import {offered} from '../place.ts'

/** The notch window shows a conversation in the Mac app, the workspace itself anywhere else. */
const shows=view==='notch'||(!outside&&!floats)
let now={live:false},drawn=''

const phases={listening:'Listening',speaking:'Speaking',muted:'Microphone off'}
const statuses={queued:'Waiting its turn',running:'Working',waiting:'Needs your answer'}
// With details hidden, or on a mirrored screen, the strip is above other apps for anyone to read.
const concealed=()=>!!(s.ws?.personal.discreet||s.presenting?.mirrored)
const unseen='Details are hidden'
function strip(t,hide) {
  const work=t.work.map((run,i)=>`<li><span class="clip">${hide?'Request '+(i+1):h(run.words)}</span><small>${statuses[run.status]||''}</small>
    ${button('Stop','talk-cancel',run.run,'quiet',`aria-label="${hide?'Stop request '+(i+1):'Stop: '+h(run.words)}"`)}</li>`).join('')
  // Words that cannot be read here are not sent from here either.
  const held=t.held.map(item=>`<li><span><strong>Not sent</strong> ${hide?'':h(item.words)}<small>${h(item.why)}</small></span>
    ${hide?'':button('Send','talk-held',item.id+'|yes','btn')}${button('Dismiss','talk-held',item.id+'|no','quiet')}</li>`).join('')
  return `<div class="talk-top"><i class="talk-light" aria-hidden="true"></i><strong>${phases[t.phase]||''}</strong><span class="fill"></span>
      ${button(t.muted?'Unmute':'Mute','talk-mute',String(!t.muted),'btn',`aria-pressed="${t.muted}" aria-keyshortcuts="Meta+Shift+M" data-focus="talk-mute"`)}
      ${t.phase==='speaking'?button('Stop talking','talk-quiet','','btn'):''}
      ${button('End','talk-end','','btn')}</div>
    <p class="talk-caption" aria-live="polite"></p>
    ${t.error?`<p class="talk-error" role="alert">${h(t.error)}</p>`:''}
    ${t.note?`<p class="talk-note">${h(t.note)}</p>`:''}
    ${work?`<ul class="talk-work">${work}</ul>`:''}${held?`<ul class="talk-held">${held}</ul>`:''}`
}
function show() {
  if(!shows)return
  let box=$('#talk')
  if(!now.live) {
    drawn=''
    return box?.remove()
  }
  if(!box) {
    box=document.createElement('section')
    box.id='talk'
    box.className='talk'
    box.setAttribute('aria-label','Talking with Mercury')
    document.body.append(box)
  }
  // Words and loudness change many times a second. The buttons stay where they are meanwhile.
  const hide=concealed()
  const shape=JSON.stringify([now.phase,now.muted,now.error,now.note,now.work,now.held,hide])
  if(shape!==drawn) {
    const focus=box.contains(document.activeElement)?document.activeElement.dataset.focus:''
    box.innerHTML=strip(now,hide)
    drawn=shape
    if(focus)$('[data-focus="'+focus+'"]',box)?.focus()
  }
  const caption=$('.talk-caption',box),words=hide?unseen:now.heard||now.saying||''
  if(caption.textContent!==words)caption.textContent=words
  $('.talk-light',box).style.transform=`scale(${1+(now.level||0)})`
}
function apply(state) {
  const was=now.live
  now=state?.live?state:{live:false}
  show()
  if(was!==now.live) {
    announce(now.live?'Listening.':'Talking ended.')
    draw()
  }
}
window.addEventListener('talk-state',event=>apply(event.detail))
// Hiding details, or a screen that starts being shown, takes effect before the next word.
afterDraw(()=>{if(now.live)show()})

/** Starts listening, or says why it cannot. */
export async function talk() {
  if(!s.ws)return
  const thread=mainThread(lead().id)
  if(!thread)return
  try {
    apply(await api('talk/start',{workspace:s.ws.id,thread:thread.id}))
  } catch(error) {
    await refused(error,thread)
  }
}
/** Where this Mac cannot understand the language itself, the speech model it already has can still dictate. */
async function refused(error,thread) {
  // A rule that forbids talking forbids dictating too.
  if(error.status===403)throw error
  const models=await api('voice/models').catch(()=>[])
  if(!Array.isArray(models)||!models.some(model=>model.status==='installed'))throw error
  // Dictated words go into a message box, which the notch does not have.
  const box=!floats||view==='ask'
  dialog('Talking is not available',`<p class="dialog-hint">${h(error.message)}</p>
    <p>${box?'You can dictate a message':'The microphone button in the chat dictates a message'} with the speech model already on this Mac. Nothing is downloaded.</p>
    <footer class="form-end">${button('Cancel','dismiss','','quiet')}${box?button('Dictate instead','talk-dictate',thread.id,'primary'):button('Open the chat','talk-chat','','primary')}</footer>`,
    {form:false,width:460})
}
on('talk-start',talk)
on('talk-chat',()=>{
  dismiss()
  return showMain({route:'agents/'+lead().id})
})
on('talk-dictate',async id=>{
  dismiss()
  if(!floats)await navigate('agents/'+lead().id)
  await fire('voice',id)
})
const post=(what,body={})=>api('talk/'+what,body)
on('talk-mute',muted=>post('mute',{muted:muted==='true'}))
on('talk-quiet',()=>post('quiet'))
on('talk-end',()=>post('end'))
on('talk-cancel',run=>post('cancel',{run}))
on('talk-held',key=>{
  const [id,answer]=key.split('|')
  return post('held',{id:Number(id),send:answer==='yes'})
})
document.addEventListener('keydown',event=>{
  if(!now.live||event.repeat||!(event.metaKey||event.ctrlKey)||!event.shiftKey||event.key.toLowerCase()!=='m')return
  event.preventDefault()
  guard(fire)('talk-mute',String(!now.muted))
})
window.addEventListener('workspace-changing',()=>{
  if(!now.live)return
  apply({live:false})
  guard(post)('end')
})

// A window that appears during a conversation asks where it stands, once.
let asked=view!=='notch'
afterDraw(guard(async()=>{
  if(asked||!s.ws||!offered('talk'))return
  asked=true
  const found=await api('talk?workspace='+s.ws.id).catch(()=>null)
  if(found?.state)apply(found.state)
}))

let info=null,loaded=''
const here=()=>s.ws&&s.page==='settings'&&s.id==='mercury'&&can('ask')
afterDraw(guard(async()=>{
  const wanted=here()?s.ws.id+'|'+s.ws.personal.talkLanguage:''
  if(wanted===loaded)return
  loaded=wanted
  if(!wanted)return
  info=await api('talk?workspace='+s.ws.id)
  if(here())draw()
}))
on('talk-sample',()=>post('sample',{workspace:s.ws.id}))

export function talkSettings() {
  if(!offered('talk'))return ''
  if(!can('ask'))return block('Talking',setting('Talk to Mercury','Speaking and listening use this Mac’s own speech.',muted('Needs the Mac app')))
  const p=s.ws.personal
  const keys=askKeySetting(p)+
    setting('When you press it','Open the small window ready to type, or already listening.',choicesPref('talkStart','When you press the key',['Typing','Listening']))
  if(!info)return block('Talking',keys+setting('Speech','Checking what this Mac can do.'))
  if(!info.supported)return block('Talking',keys+setting('Speech',info.why,muted('Unavailable')))
  const languages=info.languages.length?info.languages:[p.talkLanguage]
  return block('Talking',
    setting('Talk to Mercury',info.why||'What you say becomes a message in Mercury’s chat. Sound is never kept or sent.',button('Start talking','talk-start','','btn'))+
    keys+
    setting('Language','Only understood on this Mac, never by a server.',selectPref('talkLanguage','Language',languages))+
    setting('Voice','One of the voices installed on this Mac. A change applies at the next pause.',
      `<div class="flex">${selectPref('talkVoice','Voice',[['','System voice'],...info.voices.map(v=>[v.id,v.name+' · '+v.language])])}
        ${button('Hear a sample','talk-sample','','quiet')}</div>`)+
    setting('Speaking speed','',range('talkSpeed','Speaking speed',70,160,5)))
}
