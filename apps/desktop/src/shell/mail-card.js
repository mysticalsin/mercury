// A mail card: the message the way it arrives, who it goes from, and what is known about its sending.
// Nothing leaves without a press here.
import {s,action,get,mine,needsAction,who} from './state.js'
import {icon} from './icons.js'
import {h,on,button,ib,option,rev,toast,date,clock} from './ui.js'

const state=j=>j.delivery?.state||''
const BUSY=['queued','sending','checking']
/** Nothing else can be answered while a mail may be on its way. */
export const mailHeld=j=>BUSY.includes(state(j))||state(j)==='unsure'

const wanted=j=>j.delivery?.account||j.proposal.account
const account=j=>j.senders?.find(a=>a.id===wanted(j))||j.senders?.[0]
const named=a=>a.address?a.address+' · '+a.app:a.app
const people=list=>(list||[]).join(', ')
const head=c=>[['To',people(c.to)],['Copy',people(c.cc)],['Blind copy',people(c.bcc)],['Subject',c.name]].filter(([,value])=>value)
const rows=list=>list.map(([label,value])=>`<dt>${label}</dt><dd dir="auto">${value}</dd>`).join('')
/** What the card says, for the clipboard. */
const written=c=>head(c).map(([label,value])=>label+': '+value).join('\n')+'\n\n'+c.text

/** The press on the card's Send button, or nothing when the card has no account to go from. */
export function mailSend(j) {
  const from=j.proposal?.tool==='email'&&account(j)
  return from?{...rev(j),account:from.id}:null
}

function from(j,key,fixed) {
  const chosen=account(j)
  // A mail that left, or may have, keeps the account it was given to, connected or not.
  const left=mailHeld(j)&&{app:j.delivery.app,address:j.delivery.from}
  if(!left&&!chosen)return ''
  const value=!left&&j.senders.length>1&&!fixed?`<select data-mail-account="${h(key)}" aria-label="Send from">
    ${j.senders.map(a=>option(a.id,named(a),chosen.id)).join('')}</select>`:h(named(left||chosen))
  return rows([['From',value]])
}

function said(j) {
  const saving=j.delivery?.mode==='draft', why=j.delivery?.why||''
  return ({
    queued:saving?'Saving the draft there…':'Sending…',
    sending:saving?'Saving the draft there…':'Sending…',
    checking:'Looking in Sent…',
    failed:(saving?'Not saved. ':'Not sent. ')+why,
    unsure:'Not certain whether it was sent. '+why+' Look in Sent before you send it again.'
  })[state(j)]||''
}

export function mailCard(j,full,queue) {
  const c=j.proposal, key=j.id+'|'+j.version, can=needsAction(j)&&mine(j)
  const now=state(j), busy=BUSY.includes(now), chosen=account(j)
  const press=(label,cmd,cls='btn',attrs='')=>button(label,cmd,key,cls,attrs)
  const decline=press(queue?'Dismiss':'No','deny','quiet','aria-keyshortcuts="Escape"')
  const copy=press('Copy','mail-copy','quiet')
  let buttons=''
  // Only the account it went to can be looked in, and sending from another one says so.
  const same=chosen?.id===j.delivery?.account
  if(now==='unsure')buttons=copy+(same&&chosen.look?press('Check again','mail-check'):'')+
    press('It was sent','mail-sent')+
    (chosen?.send?press(same?'Send again':h('Send again from '+(chosen.address||chosen.app)),'mail-again'):'')+
    press('Close without knowing','mail-close','quiet')
  else if(!busy){
    const main=!chosen?'Save locally':!chosen.send?'':now==='failed'?'Try again':'Send'
    buttons=decline+copy+press('Edit','edit-request')+
      (chosen?.draft?press('Save as draft there','mail-draft'):'')+
      (chosen?press('Save as file','mail-file'):'')+
      press('Show whole draft','show-request','primary','hidden')+
      (main?press(main,'approve','primary','disabled aria-keyshortcuts="Meta+Enter Control+Enter"'):'')
  }
  const note=!chosen?'This saves a private .eml draft and sends nothing. '+
      (j.barred||'To send from here, connect Gmail or Outlook in Settings, Connections.'):
    !chosen.draft||!chosen.look?'This connection can only send. It cannot save a draft there or look in Sent.':
    'It goes from this account, as written here, only when you press Send.'
  return `<section class="request${full?' full-request':''}" tabindex="-1" aria-label="Email draft" data-decision="${key}">
    <div class="line"><div class="flex">${icon('Mail',18)}<strong>${h(j.question)}</strong></div>
      ${can&&!busy&&now!=='unsure'?ib('Ellipsis','More options for this request','request-menu',key,'',17,'aria-haspopup="menu"'):''}</div>
    <dl class="mail-head">${from(j,key,!can)}${rows(head(c).map(([label,value])=>[label,h(value)]))}</dl>
    <pre data-proposed tabindex="0" aria-label="Proposed contents" dir="auto">${h(c.text)}</pre>
    ${said(j)?`<p role="status">${h(said(j))}</p>`:''}
    ${can&&!busy?`<small>${h(note)}</small>${chosen&&(!chosen.draft||!chosen.look)?button('Reconnect to add drafts','go','settings/connections','link'):''}`:''}
    ${can?`<small data-scroll-hint hidden>Read to the end to enable the button.</small>
      <div class="flex end wrap" data-answers>${buttons}</div>`:`<small>Waiting for ${h(who(j.owner))}</small>`}
  </section>`
}

/** The line under a card that is closed: where it went, with the service's own link. */
export function mailDone(j) {
  const d=j.delivery, c=j.proposal
  const open=d.link?` <a href="${h(d.link)}" target="_blank" rel="noopener noreferrer">Open in ${h(d.app)}</a>`:''
  const unsure=d.state==='unsure'?`<p>Not certain whether it was sent. Look in Sent.</p>
    ${mine(j)?button('It was sent','mail-sent',j.id+'|'+j.version,'btn'):''}`:''
  return `<p>${h(j.result)}${open}</p>${unsure}
    <details class="closed-draft"><summary>${h(c.name)}${d.at?' · '+h(date(d.at,{month:'short',day:'numeric'})+', '+clock(d.at)):''}</summary>
      <dl class="mail-head">${rows([...(d.from?[['From',d.from]]:[]),...head(c)].map(([label,value])=>[label,h(value)]))}</dl>
      <p class="prewrap">${h(c.text)}</p></details>`
}

function card(key) {
  const [id,version]=key.split('|'),j=get(id)
  if(j?.version===Number(version))return j
  toast('This card changed. Review the latest one.',true)
}
// One press at a time, whatever the card is drawn in.
const pressing=new Set()
async function once(key,run) {
  const j=card(key)
  if(!j||pressing.has(j.id))return
  pressing.add(j.id)
  try{await run(j)}finally{pressing.delete(j.id)}
}
const press=(cmd,run)=>on(cmd,key=>once(key,run))
press('mail-draft',j=>action('mail.send',{...mailSend(j),draft:true}))
press('mail-again',j=>action('mail.send',{...mailSend(j),again:true}))
press('mail-check',j=>action('mail.check',rev(j)))
press('mail-sent',j=>action('mail.sent',rev(j)))
press('mail-close',j=>action('mail.close',rev(j)))
press('mail-file',j=>action('job.respond',{...rev(j),choice:'approve'}))
on('mail-copy',async key=>{
  const j=card(key)
  if(!j)return
  await navigator.clipboard.writeText(written(j.proposal))
  toast('Mail copied')
})
document.addEventListener('change',event=>{
  const key=event.target.dataset?.mailAccount
  if(!key||!s.ws)return
  once(key,j=>{
    const c=j.proposal
    return action('mail.edit',{...rev(j),to:c.to,cc:c.cc,subject:c.name,text:c.text,account:event.target.value})
      .catch(error=>toast(error.message,true))
  })
})
