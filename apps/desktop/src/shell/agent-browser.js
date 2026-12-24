// An agent's own browser: the controls beside its chat, the sign-in card and the sites that keep
// cookies. Only the Mac app has these windows, so everything here is hidden without them.
import {s,get,runs,active,action,agents,mine,needsAction,draw,afterDraw,who} from './state.js'
import {icon} from './icons.js'
import {$,on,h,ib,button,disabled,fields,guard,confirmAction,toast} from './ui.js'
import {block,setting} from './settings-ui.js'
import {offered} from '../place.ts'
import {can,browse,browserGo,browserSites,clearBrowser} from '../native.ts'

const held=new Set(), asked=new Set(), addresses=new Map()
/** Sites with cookies by agent: a list, or null when they could not be read. */
const cookies=new Map()
let reading=false

const own=a=>offered('agentBrowser')&&can('browser')&&a&&a.kind!=='room'&&mine(a)&&a.scope==='private'
const working=id=>runs().find(j=>active(j)&&j.agentPage?.agent===id)
const failed=error=>toast(String(error?.message||error),true)
const tried=work=>async(...args)=>{try{await work(...args)}catch(error){failed(error)}}

function state(a){
  const job=working(a.id)
  if(held.has(a.id))return 'You have the browser. '+a.name+' waits.'
  if(job?.status==='waiting')return 'Waiting for your answer in the chat'
  if(job)return job.agentPage.doing
  return a.tools.includes('Browser')?'Not in use':a.name+' cannot use it. Turn on Browser under What it can use.'
}

export function ownBrowser(a){
  if(!own(a))return ''
  const busy=working(a.id)?.status==='running'&&!held.has(a.id)
  return `<section class="browser-control agent-browser" data-agent="${a.id}" aria-label="${h(a.name)}’s own browser">
    <div class="line wrap"><strong role="status">${h(state(a))}</strong>
      ${held.has(a.id)?button('Hand back','own-release',a.id,'primary'):button('Take over','own-hold',a.id,'btn')}</div>
    <form class="own-address" data-agent="${a.id}">
      ${ib('ChevronLeft','Back in own browser','own-back',a.id,'',16,disabled(busy))}
      ${ib('ChevronRight','Forward in own browser','own-forward',a.id,'',16,disabled(busy))}
      ${ib('RotateCw','Reload own browser','own-reload',a.id,'',16,disabled(busy))}
      <label>${icon('Globe',14)}<input name="url" type="text" aria-label="Address for own browser" data-focus="own-url-${a.id}" placeholder="Open an address" autocomplete="off" maxlength="2048" value="${h(addresses.get(a.id))}" ${disabled(busy)}></label>
    </form>
    <div class="flex wrap">${button(icon('Globe',14)+'Open browser','own-open',a.id,'btn')}
      ${button('Clear browser data','own-clear',a.id,'quiet')}</div>
    <small>A separate window with its own sign-ins, kept on this Mac for ${h(a.name)} only.</small>
  </section>`
}

/** The card of a run that stopped at a sign-in. */
export function signInCard(j){
  const key=j.id+'|'+j.version
  return `<section class="request" tabindex="-1" aria-label="Sign in needed" data-decision="${key}">
    <div class="flex">${icon('Lock',18)}<strong>Sign in, then continue</strong></div>
    <p class="muted">${h(j.agentName)} · Private</p>
    <pre tabindex="0" aria-label="What is needed" dir="auto">${h(j.proposal.text)}</pre>
    ${needsAction(j)?`<div class="flex end wrap">
      ${button('Open browser','own-open',j.agent,'btn')}${button('Go on without','own-without',key,'quiet')}
      ${button('Continue','own-continue',key,'primary')}</div>`:`<small>Waiting for ${h(who(j.owner))}</small>`}
  </section>`
}

/** Privacy: the sites that keep cookies in each agent's own browser. */
export function cookieSites(){
  if(!offered('agentBrowser')||!can('browser'))return ''
  const list=agents().filter(own)
  const signedIn=list.filter(a=>cookies.get(a.id)?.length)
  const rows=list.map(a=>{
    const sites=cookies.get(a.id)
    const said=sites===undefined?'Checking…':sites===null?'Could not be read':sites.length?sites.join(', '):'No cookies kept'
    return setting(a.name,said,sites===null||sites?.length?button('Sign out','own-clear',a.id,'quiet'):'','','Globe')
  }).join('')
  return `<div data-cookie-sites>${block('Sign-ins in agent browsers',rows,'kept on this Mac, one set for each agent',
    signedIn.length?button('Sign out of all','own-clear-all','','quiet'):'')}</div>`
}

async function readCookies(){
  reading=true
  let changed=false
  for(const a of agents().filter(own)){
    if(cookies.has(a.id))continue
    cookies.set(a.id,await browserSites(a.id).catch(()=>null))
    changed=true
  }
  reading=false
  if(changed)draw()
}

afterDraw(()=>{
  if(!can('browser'))return
  if($('[data-cookie-sites]')){
    if(!reading&&agents().filter(own).some(a=>!cookies.has(a.id)))readCookies()
  } else if(!reading) cookies.clear()
  const id=$('.agent-browser')?.dataset.agent
  if(id&&!asked.has(id)){
    asked.add(id)
    action('browser.state',{agent:id},{reload:false}).then(reply=>{
      if(reply.held){held.add(id);draw()}
    }).catch(()=>asked.delete(id))
  }
})

async function hold(id,wanted){
  await action('browser.hold',{agent:id,held:wanted})
  if(wanted)held.add(id)
  else held.delete(id)
  draw()
}
on('own-hold',async id=>{
  await hold(id,true)
  await tried(browserGo)(id,'show')
})
on('own-release',id=>hold(id,false))
on('own-open',tried(id=>browserGo(id,'show')))
on('own-back',tried(id=>browserGo(id,'back')))
on('own-forward',tried(id=>browserGo(id,'forward')))
on('own-reload',tried(id=>browserGo(id,'reload')))

document.addEventListener('input',e=>{
  const form=e.target.closest('.own-address')
  if(form)addresses.set(form.dataset.agent,e.target.value)
})
document.addEventListener('submit',guard(async e=>{
  if(!e.target.matches('.own-address'))return
  const url=fields(e.target).url.trim()
  if(url)await tried(browse)(e.target.dataset.agent,url.includes('://')?url:'https://'+url)
}))

function inUse(list){
  const busy=list.find(a=>working(a.id))
  if(busy)toast(busy.name+' is using its browser. Stop the run, or wait until it is done.')
  return !!busy
}
function clear(list,title,text){
  if(inUse(list))return
  confirmAction(title,text+' Cookies, storage and history are removed from this Mac. This cannot be undone.','Clear',async()=>{
    if(inUse(list))return
    for(const a of list){
      await tried(clearBrowser)(a.id)
      cookies.delete(a.id)
    }
    draw()
  })
}
on('own-clear',id=>{
  const a=get(id)
  clear([a],'Clear browser data?','This signs '+a.name+' out of every website in its own browser.')
})
on('own-clear-all',()=>clear(agents().filter(own),'Sign out of all?','This signs every agent out of every website.'))

function waiting(key){
  const [id,version]=key.split('|'),job=get(id)
  if(job?.status==='waiting'&&job.version===Number(version)&&needsAction(job))return job
  toast('This request changed. Review the latest card.',true)
}
on('own-continue',async key=>{
  const j=waiting(key)
  if(!j)return
  // Handing back and continuing are one step for the person.
  if(held.has(j.agent))await hold(j.agent,false)
  await action('job.respond',{id:j.id,version:j.version,choice:'approve'})
})
on('own-without',async key=>{
  const j=waiting(key)
  if(!j)return
  if(held.has(j.agent))await hold(j.agent,false)
  await action('browser.without',{id:j.id,version:j.version})
})
