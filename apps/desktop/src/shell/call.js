// Help while a meeting is recorded: ask the notes, read what was just said, check a statement, and a
// short suggestion at the notch. Nothing here is ever read aloud, and no words of it are drawn while
// details are hidden or the screen is mirrored.

import {api} from './api.js'
import {s,draw,afterDraw} from './state.js'
import {$,on,guard,h,button} from './ui.js'
import {offered} from '../place.ts'

/** A suggestion stays this long. */
const SHOWN=10000
const hidden=()=>!!(s.ws?.personal.discreet||s.presenting?.mirrored)

const none=()=>({question:'',answer:null,said:null,check:null,problem:'',busy:null})
let typed='',help=none()

function reset() {
  help.busy?.abort()
  help=none()
  typed=''
}
/** Puts the keyboard in the question box, when there is one. */
export function focusCall() {
  const box=$('[data-focus="call-question"]')
  box?.focus()
  return !!box
}

const passages=(list,whole)=>list?.length?`<ol>${list.map(p=>`<li value="${p.index}">${h(p.title)}${whole?`<br><small>${h(p.passage)}</small>`:''}</li>`).join('')}</ol>`:''
function answered() {
  const a=help.answer
  if(!a)return ''
  return `<div><small>${h(a.question)}</small>
    ${a.text?`<p class="call-answer">${h(a.text)}</p>`:a.done?'':'<p>Reading your notes…</p>'}
    ${a.note?`<p>${h(a.note)}</p>`:''}${passages(a.sources,a.done&&!a.text)}</div>`
}
const verdicts={fits:'This fits what you know.',differs:'This does not fit what you know.',unknown:'Cannot tell.'}
function checked() {
  const c=help.check
  if(!c)return ''
  return `<div><small>${h(c.statement)}</small><p><strong>${verdicts[c.verdict]||verdicts.unknown}</strong> ${h(c.why||'')}</p>
    ${c.source?`<p>${h(c.source.title)}: “${h(c.quote)}”</p>`:passages(c.sources)}</div>`
}
function justSaid() {
  if(!help.said)return ''
  if(!help.said.length)return '<p>Nothing was said in the last minute.</p>'
  return `<ul>${help.said.map(line=>`<li><strong>${h(line.who)}:</strong> ${h(line.text)}</li>`).join('')}</ul>`
}
/** The part of the quick window that shows while a meeting is recorded. */
export function callHelp() {
  if(!s.recording||!offered('dictation')) {
    reset()
    return ''
  }
  const on=!!s.ws.personal.callHints
  const body=hidden()?'<p>Details are hidden.</p>':
    `<form data-call><input class="input" data-focus="call-question" aria-label="Ask your notes about this call" placeholder="Ask your notes about this call" value="${h(typed)}" maxlength="500">
      <button type="submit" class="btn">Ask</button></form>
    <div class="flex">${button('Answer what I just asked','call-mine','','quiet')}${button('What was just said','call-said','','quiet')}
      ${button('Check this','call-check','','quiet','title="Checks what you typed, or else what the others said last, or what you said if they said nothing"')}
      ${help.busy?button('Stop','call-stop','','quiet'):''}</div>
    ${help.problem?`<p role="alert">${h(help.problem)}</p>`:''}${answered()}${checked()}${justSaid()}`
  return `<section class="call-help" aria-label="Help during this call" data-scroll="call">${body}
    <div class="line"><span>Suggestions at the notch<small>${s.ws.personal.notch?'When they ask or object. Gone after ten seconds.':'Turn on the notch to see them.'}</small></span>
      ${button('<i></i>','setting','personal|callHints|'+!on,'switch',`role="switch" data-focus="switch-callHints" aria-label="Suggestions at the notch" aria-checked="${on}"`)}</div></section>`
}

/** One request at a time. Asking again, or Stop, ends the one before. */
async function run(work) {
  help.busy?.abort()
  const busy=new AbortController()
  Object.assign(help,{answer:null,said:null,check:null,problem:'',busy})
  draw()
  try {
    await work(busy.signal)
  } catch(error) {
    if(!busy.signal.aborted)help.problem=error.message
  }
  if(help.busy===busy)help.busy=null
  draw()
}
async function post(path,body,signal) {
  const response=await fetch('/api/'+path,{method:'POST',signal,headers:{'X-Mercury':'local','Content-Type':'application/json'},body:JSON.stringify(body)})
  if(!response.ok)throw new Error((await response.json().catch(()=>({}))).detail||'Mercury could not do that.')
  return response
}
/** The answer arrives line by line and is shown as it comes. */
function ask(question) {
  return run(async signal=>{
    const reader=(await post('call/ask',{question},signal)).body.getReader()
    const text=new TextDecoder()
    let held=''
    for(;;) {
      const {value,done}=await reader.read()
      if(done||signal.aborted)break
      const lines=(held+text.decode(value,{stream:true})).split('\n')
      held=lines.pop()
      for(const line of lines) {
        const part=JSON.parse(line)
        if(part.kind==='sources')help.answer={question:part.question,sources:part.sources,text:'',note:'',done:false}
        else if(part.kind==='text')help.answer.text+=part.text
        else Object.assign(help.answer,{text:part.text,note:part.note,done:true})
      }
      draw()
    }
  })
}
on('call-mine',()=>ask(''))
on('call-said',()=>run(async()=>{help.said=(await api('call/said')).said}))
on('call-check',()=>run(async signal=>{help.check=await (await post('call/check',{statement:typed.trim()},signal)).json()}))
on('call-stop',()=>{
  help.busy?.abort()
  help.busy=null
  draw()
})
document.addEventListener('input',event=>{
  if(event.target.dataset.focus==='call-question')typed=event.target.value
})
document.addEventListener('submit',event=>{
  if(!event.target.matches('[data-call]'))return
  event.preventDefault()
  if(typed.trim())guard(ask)(typed.trim())
})
window.addEventListener('workspace-changing',reset)

let hint=null,after=0,looking=false,looked=-1,gone
function dropHint() {
  clearTimeout(gone)
  const was=hint
  hint=null
  return was
}
export function hintCard() {
  if(!hint||!s.recording||!s.ws.personal.callHints||hidden())return ''
  return `<div class="call-hint"><small>They said: ${h(hint.heard)}</small><p>${h(hint.text)}</p>
    <div class="line"><small>From ${h(hint.title)}</small>${button('Dismiss','call-hint-off','','quiet')}</div></div>`
}
on('call-hint-off',()=>{
  dropHint()
  draw()
})
/** Asks once for each second of the recording, while nothing is shown. */
export async function lookForHint() {
  const tape=s.recording
  if(!tape){
    after=0
    looked=-1
  }
  if(!tape||!s.ws?.personal.callHints||hidden()){
    if(dropHint())draw()
    return
  }
  if(tape.paused||hint||looking||tape.seconds===looked)return
  looked=tape.seconds
  looking=true
  const asked=Date.now()
  try {
    const found=await api('call/hint?after='+after)
    after=found.next
    if(found.hint&&Date.now()-asked<found.hint.left&&s.recording&&!hidden()){
      hint=found.hint
      gone=setTimeout(()=>{hint=null;draw()},SHOWN)
      draw()
    }
  } catch {
    // Nothing to suggest, and nothing to say about it in the middle of a call.
  } finally {
    looking=false
  }
}
// Hiding details, or a screen that starts being shown, takes the words away at once.
afterDraw(()=>{if(hint&&hidden())lookForHint()})
