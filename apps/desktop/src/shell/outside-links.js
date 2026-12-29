// On a server: the web address that starts a schedule, and public links to a page. Both are off
// until an owner or admin of the workspace allows them. A Mac on its own offers neither.
import {api} from './api.js'
import {s,get,all,action,afterDraw,draw,path} from './state.js'
import {button,confirmAction,date,dialog,footer,h,on,toast} from './ui.js'
import {block,setting,muted} from './settings-ui.js'
import {onServer} from '../place.ts'

/** Everything that can be reached from outside, as far as this person may see it. */
const links=()=>api(path()+'/action/links.list',{})
const day=stamp=>date(stamp,{year:'numeric',month:'short',day:'numeric'})
const shown=(label,value)=>`<label class="field">${h(label)}<input readonly value="${h(value)}" onfocus="this.select()"></label>`
const back=(cmd,key,label)=>`<footer class="form-end">${button(label,cmd,key,'quiet')}${button('Close','dismiss','','btn')}</footer>`

// The block in Settings, Workspace. Read once per visit to the page.
let report=null,asked='',failed=''
const here=()=>!!onServer()&&!!s.ws&&s.page==='settings'&&s.id==='workspace'
async function load(){
  const wid=s.ws.id
  asked=wid
  failed=''
  try{
    const answer=await links()
    if(!answer.allowed)throw new Error('The server gave no answer.')
    if(asked===wid)report={wid,...answer}
  }
  catch(error){failed=error.message}
  if(here())draw()
}
afterDraw(()=>{
  if(!here()){report=null;asked=''}
  else if(asked!==s.ws.id)load()
})

const KINDS={
  hooks:['Start schedules from outside','A schedule can get a signed web address, so another system can start it.',
    'Whoever owns a schedule can make a web address for it. A message signed with its key starts a run, with the same limits and questions as a run by the clock.'],
  pages:['Public pages','A page can be shown to anyone who has its long link, until a date.',
    'Whoever writes a page can publish a copy of it. Anyone with the link can read that copy without an account.']
}
const stopButton=(cmd,key,name)=>button('Stop',cmd,key,'quiet danger',`aria-label="Stop ${h(name)}"`)
function rows(){
  const hooks=report.hooks.map(k=>{
    const name=k.name||'A schedule of '+k.owner
    return setting(name,'Web address for a schedule · made '+day(k.made),stopButton('link-stop-hook',k.schedule,'the web address of '+name))
  })
  const pages=report.pages.map(p=>setting(p.title,'Public page until '+day(p.until)+(p.mine?'':' · '+p.owner),
    `<div class="flex"><a class="btn" href="${h(p.address)}" target="_blank" rel="noopener noreferrer">Open</a>${stopButton('link-stop-page',p.id,'the public link to '+p.title)}</div>`))
  return [...hooks,...pages].join('')
}
export function outsideSettings(){
  if(!onServer())return ''
  if(failed)return block('Links from outside',setting('Could not be read',failed,button('Try again','links-refresh','','quiet')))
  if(!report||report.wid!==s.ws.id)return block('Links from outside','<p class="dialog-hint" role="status">Reading…</p>')
  const switches=Object.entries(KINDS).map(([key,[label,hint]])=>{
    const value=report.allowed[key]
    const control=report.admin?button('<i></i>','links-switch',key,'switch',`role="switch" aria-checked="${value}" aria-label="${h(label)}"`):muted(value?'Allowed':'Off')
    return setting(label,hint,control)
  }).join('')
  return block('Links from outside',switches+rows(),report.admin?'everything open in this workspace':'what you have opened')
}
async function changed(done){
  await load()
  toast(done)
}
on('links-refresh',load)
on('links-switch',key=>{
  const [label,,warning]=KINDS[key]
  const allow=async value=>{
    await action('links.allow',{...report.allowed,[key]:value})
    await changed(value?label+': allowed':label+': off')
  }
  if(report.allowed[key])return confirmAction('Switch this off?',
    'Every '+(key==='hooks'?'web address of a schedule':'public link')+' in this workspace stops at once. Switching it on again does not bring them back.','Switch off',()=>allow(false),true)
  confirmAction('Allow: '+label+'?',warning,'Allow',()=>allow(true))
})
on('link-stop-hook',schedule=>confirmAction('Stop this web address?','Messages sent to it no longer start anything.','Stop',
  async()=>{await action('hook.stop',{schedule});await changed('Web address stopped')},true))
on('link-stop-page',id=>confirmAction('Stop this public link?','It ends at once. Nobody can read the page through it any more.','Stop',
  async()=>{await action('page.unpublish',{id});await changed('Public link stopped')},true))

// The web address of one schedule.
on('hook-setup',async id=>{
  const item=get(id), found=await links()
  if(!item)return
  const hook=found.hooks.find(k=>k.schedule===id)
  if(!found.allowed.hooks)return dialog('Start from outside',
    `<p>An owner or admin of this workspace has to allow this first, in Settings, Workspace.</p>${back('schedule',id,'Back to schedule')}`,{form:false})
  dialog('Start from outside',`<p class="dialog-hint">A signed message to this address starts “${h(item.name)}” while the schedule is on. The run has the same limits and questions as one by the clock. Words in the message are read as information, and then nothing changes without your yes.</p>
    ${hook?shown('Web address',hook.address)+`<p class="dialog-hint">Its key was shown when it was made. A new key ends the old one.</p>
    <footer class="form-end">${button('Back to schedule','schedule',id,'quiet')}${button('Stop','hook-stop',id,'quiet danger')}${button('New key','hook-make',id,'btn')}</footer>`:
    `<footer class="form-end">${button('Back to schedule','schedule',id,'quiet')}${button('Make a web address','hook-make',id,'primary')}</footer>`}`,{form:false,width:560})
})
on('hook-make',async schedule=>{
  const made=await action('hook.make',{schedule})
  dialog('Copy the key now',`<p>It is shown only this once. Keep it where your other system keeps its secrets.</p>
    ${shown('Web address',made.address)}${shown('Key',made.key)}
    <p class="dialog-hint">Send a POST with the message as text, up to 16 KB, and two headers. X-Mercury-Time: the time in seconds since 1970. X-Mercury-Signature: sha256= followed by the HMAC-SHA256, in hex, of the time, a dot and the message, with this key. A time more than five minutes off is refused, a message is taken once, and the address takes 60 an hour.</p>
    ${back('schedule',schedule,'Back to schedule')}`,{form:false,width:560})
})
on('hook-stop',async schedule=>{
  await action('hook.stop',{schedule})
  toast('Web address stopped')
})

// Public links to one page.
async function publishPanel(id){
  const file=get(id), found=await links()
  if(!file)return
  if(!found.allowed.pages)return dialog('Public link',
    '<p>An owner or admin of this workspace has to allow public pages first, in Settings, Workspace.</p>'+back('preview',id,'Back to page'),{form:false})
  const current=found.pages.filter(p=>p.page===id&&p.mine)
  const list=current.map(p=>shown('Public link until '+day(p.until),p.address)+
    `<div class="line"><span>Made ${day(p.made)}</span>${button('Stop','page-unlink',id+'|'+p.id,'quiet danger')}</div>`).join('')
  dialog('Public link to “'+file.name+'”',`${list}
    <p>Publishing makes a copy of the saved page. <strong>Anyone who has the link can read it, without an account.</strong> Later changes are not shown until you publish again. Pictures and speaker notes are left out, and links become plain text.</p>
    <label class="field">Ends after<select name="days"><option value="1">1 day</option><option value="7" selected>7 days</option><option value="30">30 days</option><option value="90">90 days</option><option value="365">1 year</option></select></label>
    ${footer(current.length?'Publish another copy':'Publish')}`,{width:560,submit:async values=>{
      const made=await action('page.publish',{page:id,version:get(id)?.version??file.version,days:Number(values.days)})
      dialog('Published',`<p>Anyone with this link can read the page until ${h(day(made.until))}.</p>${shown('Public link',made.address)}
        ${back('page-public',id,'All links of this page')}`,{form:false,width:560})
    }})
}
on('page-public',publishPanel)
on('page-unlink',async key=>{
  const [id,link]=key.split('|')
  await action('page.unpublish',{id:link})
  toast('Public link stopped')
  await publishPanel(id)
})

/** The line of a schedule's facts, for its owner on a server. */
export const hookLine=item=>onServer()?`<div class="line"><span>Start from outside</span>${button('Web address','hook-setup',item.id,'quiet')}</div>`:''
/** The button above a written page, for its owner on a server. */
export const publicButton=file=>onServer()&&!file.table?button('Public link','page-public',file.id,'quiet'):''
