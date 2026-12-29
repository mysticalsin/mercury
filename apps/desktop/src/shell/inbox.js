// Things in connected apps that need the person: the page where looking is switched on, the entries
// in Needs you and the reply. Every text from an app is inert text here.
import {s,get,action,lead,refresh} from './state.js'
import {$,on,h,button,row,dialog,field,area,footer,toast,fire,relative,confirmAction,dismiss} from './ui.js'
import {icon} from './icons.js'
import {date,clock} from './time.js'
import {onServer} from '../place.ts'
import {undoable} from './needs.js'

const glyphs={mail:'Mail',invite:'CalendarDays',issue:'ListChecks',review:'ListChecks'}
const glyph=item=>glyphs[item.about]||'MessageCircle'
const web=url=>/^https?:\/\//i.test(url||'')
const when=stamp=>stamp?date(stamp)+' '+clock(stamp):'not yet'

export const incomingTicket=item=>button(`${icon(glyph(item),20)}<span class="fill">
  <strong class="clip">${h(item.title||item.from)}</strong><span class="clip">${h(item.from)} · ${h(item.app)}</span></span>
  <small>${item.at?h(relative(item.at)):''}</small>`+icon('ChevronRight',14),'incoming-open',item.id,'ticket')

/** The rows of the menu of an entry from a connected app. */
export const incomingRows=item=>(web(item.link)?row('ArrowUpRight','Open in '+item.app,'visit',item.link):'')+
  (item.about==='invite'?'':row('PenTool','Draft a reply','inbox-draft',item.id))+
  row('Check','Done','inbox-done',item.id)+row('X','Dismiss','inbox-dismiss',item.id)+
  (item.sender?row('CircleX','Mute '+item.from,'inbox-mute',item.id):'')

/** Said above the list when what came from the apps is old or could not be read. */
export function staleLine(){
  const apps=s.ws.inbox.apps
  if(!apps?.stale)return ''
  return `<p class="muted small-copy stale-apps">Connected apps last read ${h(when(apps.looked))}.
    ${apps.why?h(apps.why):''}</p>`
}

/** "Check now". False when no account is looked at. */
export async function checkApps(){
  if(!s.ws.inbox.apps)return false
  await action('inbox.check',{})
  return true
}

on('incoming-open',id=>{
  const item=get(id)
  if(!item)return toast('This entry is no longer there.')
  dialog(item.title||item.from,`<p class="dialog-hint">${h(item.from)}${item.sender&&item.sender!==item.from?' · '+h(item.sender):''} · ${h(item.app)}</p>
    <p>${h(item.excerpt)}</p>
    <small>Only these first lines are kept here.</small>
    <div class="line">${web(item.link)?button('Open in '+h(item.app),'visit',item.link,'quiet'):''}
      ${button('Dismiss','inbox-dismiss',id,'quiet')}${button('Done','inbox-done',id,'btn')}
      ${item.about==='invite'?'':button('Draft a reply','inbox-draft',id,'primary')}</div>`,{form:false,width:520})
})

const restore=id=>action('inbox.restore',{id})
on('inbox-done',async id=>{
  dismiss()
  await action('inbox.done',{id})
  undoable('Done',()=>restore(id))
})
on('inbox-dismiss',async id=>{
  dismiss()
  const {offer,named}=await action('inbox.dismiss',{id})
  undoable('Dismissed',()=>restore(id))
  if(offer)confirmAction('Mute '+named+'?',(offer.startsWith('@')?'Nothing from addresses at '+offer.slice(1):'Nothing from this sender')+
    ' will be listed. You can undo this under Look in connected apps.','Mute',()=>action('inbox.mute',{value:offer}))
})
on('inbox-mute',async id=>{
  const value=get(id)?.sender
  if(!value)return
  dismiss()
  await action('inbox.mute',{value})
  undoable('Muted',()=>action('inbox.unmute',{value}))
})

on('inbox-draft',id=>{
  const item=get(id)
  if(!item)return toast('This entry is no longer there.')
  const helper=lead()
  const ask=button('Let '+h(helper.name)+' write it','inbox-ask',id,'btn')
  const told=`<p class="dialog-hint">${h(helper.name)} gets the first lines and writes with its own model. Nothing leaves until you press Send on the card.</p>`
  if(item.about!=='mail')return dialog('Draft a reply',told+`<div class="line">${button('Cancel','dismiss','','quiet')}${ask}</div>`,{form:false,width:480})
  dialog('Draft a reply',told+ask+`<p class="dialog-hint">Or write it yourself. It becomes a mail card to ${h(item.sender)} in the same thread.</p>
    ${field('subject','Subject',/^re:/i.test(item.title)?item.title:('Re: '+item.title).slice(0,180),'required maxlength="180" autocomplete="off"')}
    ${area('text','Message','','required rows="7" maxlength="50000"')}
    ${footer('Make the card')}`,{width:550,submit:async values=>{
      const job=await action('inbox.reply',{id,...values})
      dismiss()
      await fire('job',job.id)
      return false
    }})
})
on('inbox-ask',async id=>{
  dismiss()
  const job=await action('inbox.draft',{id})
  await fire('job',job.id)
})

async function setup(){
  const wid=s.ws.id
  const {accounts,model,closed,muted}=await action('inbox.page',{},{reload:false})
  if(s.ws?.id!==wid)return
  const server=onServer()
  const account=a=>{
    if(a.cannot)return `<div class="card stack"><strong class="clip">${h(a.app)}${a.name?' · '+h(a.name):''}</strong>
      <small>${h(a.cannot)}</small></div>`
    const key=(on,cloud)=>a.id+'|'+(on?1:0)+'|'+(cloud?1:0)
    return `<div class="card stack" data-account="${h(a.id)}">
      <div class="line"><strong class="fill clip">${h(a.app)}${a.name?' · '+h(a.name):''}</strong>
        ${a.on?button('Switch off','inbox-watch',key(false,false),'quiet'):button('Switch on','inbox-watch',key(true,false),'btn')}</div>
      <small>Reads: ${h(a.reads)}</small>
      ${a.on?`<small>Last read ${h(when(a.looked))}.${a.why?' '+h(a.why):''}</small>
        <div class="line"><small class="fill">${a.cloud?'A cloud model may sort what the rules found.':'No cloud model sorts this account.'}</small>
        ${button(a.cloud?'Stop using a cloud model':'Allow a cloud model','inbox-watch',key(true,!a.cloud),'quiet')}</div>`:''}
    </div>`
  }
  const aside=closed.map(e=>`<div class="line"><div class="fill"><strong class="clip">${h(e.title||e.from)}</strong>
      <small>${h(e.from)} · ${h(e.app)} · ${{done:'Done',dismissed:'Dismissed',sorted:'Set aside by the model'}[e.state]||''}</small></div>
      ${button('Restore','inbox-back',e.id,'quiet')}</div>`).join('')+
    muted.map(value=>`<div class="line"><span class="fill clip">Muted: ${h(value)}</span>${button('Unmute','inbox-unmute',value,'quiet')}</div>`).join('')
  dialog('Look for things that need me',`
    <p class="dialog-hint">Off until you switch it on for an account. Mercury then reads it at most once an hour while ${server?'the server runs, also when your computer is off':'the app runs, never while this Mac sleeps'}, and when you press Check now (once in two minutes, 30 times a day). It lists what is addressed to you and has no answer, keeps a short excerpt and a link, and changes nothing there.</p>
    <p class="dialog-hint">Rules ${server?'on the server':'on this Mac'} pick the entries. ${model?'A model '+(server?'on the server':'on this Mac')+' ('+h(model)+') may then set aside what does not need you.':'No model '+(server?'on the server':'on this Mac')+' is ready, so only the rules sort.'} A cloud model only where you allow it for an account.</p>
    ${accounts.map(account).join('')||`<p>No connected account can be read for this. Connect Gmail, Outlook, Google Calendar, Slack, GitHub, GitLab or Jira Data Center first.</p>${button('Connected apps','inbox-connect','','btn')}`}
    ${aside?`<h3>Set aside and muted</h3><div class="stack">${aside}</div>`:''}`,{form:false,width:560,cls:'inbox-setup'})
}
on('inbox-setup',setup)
on('inbox-connect',()=>{dismiss();return fire('go','settings/connections')})
on('inbox-watch',async key=>{
  const [account,on_,cloud]=key.split('|')
  await action('inbox.watch',{account,on:on_==='1',cloud:cloud==='1'})
  await setup()
})
on('inbox-back',async id=>{await restore(id);await setup()})
on('inbox-unmute',async value=>{await action('inbox.unmute',{value});await setup()})
