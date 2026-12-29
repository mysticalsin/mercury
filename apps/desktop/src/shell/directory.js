// Settings, Connections: the app directory and the person's own connections.
// Everything a server or a vendor wrote is inert text here.
import {can,openLink} from '../native.ts'
import {s,all,mine,draw,navigate} from './state.js'
import {api} from './api.js'
import {icon,face} from './icons.js'
import {$,on,h,button,dialog,dismiss,field,area,select,footer,confirmAction,toast,fail,fire,searchField} from './ui.js'
import {block,setting,open} from './settings-ui.js'
import {here,offered} from '../place.ts'
import {atHiring,levelBody,levelSelect,levelOf} from './levels.js'

let connected=null, directory=null, loading=false, failure='', query='', wanted=''
const waiting=new Set()
window.addEventListener('hashchange',()=>{connected=null;failure=''})

const webAddress=url=>/^https?:\/\//i.test(url)?url:''
function visit(url){
  if(!webAddress(url))return
  if(can('links'))openLink(url)
  else window.open(url,'_blank','noopener,noreferrer')
}
on('visit',visit)

async function load(){
  if(loading)return
  loading=true
  try{
    const [connections,apps]=await Promise.all([api('connections'),directory||api('apps')])
    connected=connections
    directory=apps
    failure=''
    // A sign-in opened before this page was drawn is still waited for.
    for(const p of connections.pending)wait(p.id)
  }catch(error){failure=error.message;wanted=''}
  loading=false
  draw()
}
const reload=async()=>{connected=null;await load()}
on('apps-retry',()=>{failure='';draw()})

// An unsaved note is kept by the notes page, which may never have been opened in this window. Signing
// out or closing the account takes it away from here, which is always loaded.
window.addEventListener('workspace-changing',()=>{
  if(!s.closed)return
  try{for(const key of Object.keys(localStorage))if(key.startsWith('mercury.noteDraft/'))localStorage.removeItem(key)}catch{}
})

const statusText={connected:'Connected',needs_sign_in:'Needs sign in',unreachable:'Can’t reach'}
const status=c=>c.forbidden?'Set by your organization':c.blocked?'Blocked by On-device only':statusText[c.status]||c.status
const offText=()=>'On-device only is on, so online apps, your own servers on other computers and connected programs are off. To use them, turn it off under Settings, Models and keys.'

/** Not working for a reason the person can put right from here. */
const broken=c=>!c.forbidden&&!c.blocked&&c.status!=='connected'
function row(c){
  const what=c.error||(c.kind==='app'?c.account:c.where)||''
  const detail=[what,c.sendOnly&&'Can only send. It cannot read yet.',c.accounts>1&&c.isDefault&&'Default account']
    .filter(Boolean).join(' · ')
  const named=verb=>`aria-label="${verb} ${h(c.name)}"`
  const again=broken(c)&&c.kind!=='program'?button('Reconnect','conn-reconnect',c.id,'primary',named('Reconnect')):''
  const reading=c.sendOnly&&!broken(c)&&!c.blocked?button('Add reading','conn-reconnect',c.id,'quiet',named('Add reading to')):''
  const retry=c.status==='unreachable'&&!c.blocked?button('Retry','conn-retry',c.id,'quiet',named('Retry')):''
  return setting(c.name,detail,`${again}${reading}${retry}${button(h(status(c))+icon('ChevronRight',14),'conn-open',c.id,'quiet',`aria-label="${h(c.name)}: ${h(status(c))}" data-focus="conn-${c.id}"`)}`,'','Plug')
}
const pendingRow=p=>setting(p.name,'Waiting for sign-in. Finish in your browser.',
  `${button('Open sign-in page','visit',p.url,'quiet')}${button('Cancel','signin-cancel',p.id,'quiet')}`,'','Clock3')

function appRows(){
  const wanted=query.trim().toLowerCase()
  const found=directory.apps.filter(a=>a.name.toLowerCase().includes(wanted)||a.category.toLowerCase().includes(wanted))
  if(!found.length)return setting('No app matches','Try another name or category, or add your own server.')
  return found.map(a=>setting(a.name,a.category,open(connected.connections.some(c=>c.app===a.name)?'Add another':'Connect','app-page',a.name))).join('')
}

/** A record that can no longer be read can only be removed. */
const damagedRow=id=>setting('Damaged connection','Its settings can’t be read. Remove it and connect again.',
  button('Remove','conn-remove',id,'quiet danger'),'','Plug')
on('conn-remove',id=>confirmAction('Remove the damaged connection?','What '+here()+' keeps about it is deleted. Remove the access at the vendor too.','Remove',async()=>{
  await api(`connections/${id}/disconnect`,{})
  await reload()
},true))

export function appDirectory(){
  if(!connected&&!failure)load()
  if(failure)return block('Apps',setting('Connections could not be read',failure,button('Retry','apps-retry','','btn')))
  if(!connected)return block('Apps',setting('Reading your connections…',''))
  // Another page asked for one app. It opens once this page is on screen.
  if(wanted&&s.page==='settings'&&s.id==='connections'){
    const name=wanted
    wanted=''
    setTimeout(()=>fire('app-page',name))
  }
  // Broken ones come first. The rest keep their order.
  const rows=[...connected.connections].sort((a,b)=>broken(b)-broken(a)).map(row).join('')+connected.pending.map(pendingRow).join('')+(connected.damaged||[]).map(damagedRow).join('')
  return block('Apps',
    (connected.onDeviceOnly?setting('On-device only',offText(),open('Open','go','settings/plans',true),'','Shield'):'')+
    (rows||setting('No app yet','Connect one below. No agent can use it until you allow that agent.'))+
    setting('Add your own MCP server',connected.noCustomServers?'Set by your organization.':'Connect a server by its address.',connected.noCustomServers?button('Add server','own-server','','btn','disabled'):open('Add server','own-server'),'','Plus')+
    (offered('localTools')?setting('Run an MCP program',connected.noPrograms?'Set by your organization.':'A server that runs as a program on this computer.',connected.noPrograms?button('Add program','own-program','','btn','disabled'):open('Add program','own-program'),'','Terminal'):''),
    'each asks before it changes anything')+
    block('App directory',`<div class="setting-row">${searchField('Search apps',`data-focus="app-query" value="${h(query)}"`)}</div>${appRows()}`,
      directory.apps.length+' apps')
}
document.addEventListener('input',event=>{
  if(event.target.dataset.focus!=='app-query')return
  query=event.target.value
  draw()
})
on('connect-app',name=>{wanted=name;navigate('settings/connections')})
// A new agent's setup offers this beside each app it needs, without leaving the chat.
on('app-connect',async name=>{
  directory||=await api('apps')
  connected||=await api('connections')
  await fire('app-page',name)
})
on('find-app',()=>$('[data-focus=app-query]')?.focus())

// Signing in

/** Answers a connect or reconnect: either connected, or waiting for the browser. */
async function began(data,name){
  if(data.connection){
    await reload()
    return show(data.connection.id)
  }
  const {id,url}=data.signIn
  await reload()
  const box=dialog('Finish signing in',`<p class="dialog-hint">Sign in to ${h(name)} in your browser. This window updates when you are done.</p>
    <p role="status">Waiting for sign-in…</p>
    <footer class="form-end">${button('Cancel sign-in','signin-cancel',id,'quiet')}${button('Open sign-in page','visit',url,'primary')}</footer>`,{form:false})
  box.dataset.signin=id
  visit(url)
  wait(id)
}
async function wait(id){
  if(waiting.has(id))return
  waiting.add(id)
  const page=()=>$(`#dialog[open] [data-signin="${CSS.escape(id)}"]`)
  try{
    const {connection}=await api(`sign-ins/${id}/finish`,{})
    const watching=page()
    await reload()
    toast(connection.name+' is connected.')
    if(watching)await show(connection.id)
  }catch(error){
    const box=page()
    await reload()
    if(box){
      $('[role=status]',box).textContent=''
      fail(error)
    }
  }finally{waiting.delete(id)}
}
on('signin-cancel',async id=>{
  await api(`sign-ins/${id}/cancel`,{})
  if($(`#dialog[open] [data-signin="${CSS.escape(id)}"]`))dismiss()
  await reload()
})

// One app of the directory

function input(f,keep=false){
  const optional=f.optional||keep
  const label=f.label+(keep?' (leave empty to keep it)':f.optional?' (optional)':'')
  const attrs=`${optional?'':'required'} autocomplete="off" maxlength="8192"`
  const control=f.kind==='choice'?
    select(f.id,label,[...(optional?[['','Choose…']]:[]),...f.options.map(o=>[o.value,o.label])],'',attrs):
    field(f.id,label,'',attrs+(f.kind==='secret'?' type="password"':' type="text" spellcheck="false"'))
  return control+(f.hint?`<small>${h(f.hint)}</small>`:'')
}
const values=(data,fields)=>Object.fromEntries(fields.map(f=>[f.id,data[f.id]||'']).filter(([,v])=>v!==''))
const link=(label,url)=>webAddress(url)?button(h(label),'visit',url,'link'):''
function way(m){
  // Nothing to fill in or press for a way this server cannot use.
  if(m.signIn==='mac_only')return `<p>${h(m.needs)}</p><div class="flex wrap">${link('Vendor instructions',m.docs)}</div>`
  return `<p>${h(m.needs)}</p>${m.redirect?`<p>Redirect address: <code>${h(m.redirect)}</code></p>`:''}
    ${m.note?`<p class="dialog-hint">${h(m.note)}</p>`:''}
    <div class="flex wrap">${link('Get it from the vendor',m.get)}${link('Vendor instructions',m.docs)}</div>
    ${m.fields.map(f=>input(f)).join('')}`
}
on('app-page',name=>{
  const app=directory.apps.find(a=>a.name===name)
  if(!app)return
  let method=app.methods.find(m=>m.signIn!=='mac_only')||app.methods[0]
  const form=dialog(app.name,`<small>${h(app.category)}</small>
    ${app.methods.length>1?select('method','How to connect',app.methods.map(m=>[m.id,m.label]),method.id):''}
    <div class="way stack">${way(method)}</div>
    <p class="dialog-hint">The connection is yours alone. Keys and sign-ins are kept in ${here()}’s protected storage, and no agent can use the app until you allow it.</p>
    ${footer('Connect')}`,{width:480,submit:async data=>{
      await began(await api('connections',{app:app.name,method:method.id,values:values(data,method.fields)}),app.name)
      return false
    }})
  const usable=()=>{$('[type=submit]',form).hidden=method.signIn==='mac_only'}
  usable()
  form.onchange=event=>{
    if(event.target.name!=='method')return
    method=app.methods.find(m=>m.id===event.target.value)
    $('.way',form).innerHTML=way(method)
    usable()
  }
})

// Own server or program

on('own-server',()=>dialog('Add your own MCP server',`
  ${field('name','Name','','required maxlength="60" autocomplete="off" autofocus')}
  ${field('url','Server address','','type="url" required maxlength="2048" placeholder="https://example.com/mcp" autocomplete="off"')}
  ${field('token','Token (optional)','','type="password" maxlength="8192" autocomplete="off"')}
  <details><summary>Advanced</summary><div class="stack">
    ${field('header','Header for the token (optional)','','maxlength="100" autocomplete="off" spellcheck="false" placeholder="X-API-Key"')}
    <small>Without one, the token is sent as a bearer token.</small>
    ${field('clientId','OAuth client ID (optional)','','maxlength="512" autocomplete="off" spellcheck="false"')}
    <small>Only when the server’s team gave you one. Use it instead of a token.</small>
    ${connected?.redirect?`<small>If they ask for a redirect address, give them <code>${h(connected.redirect)}</code></small>`:''}</div></details>
  <p class="dialog-hint">Without a token Mercury connects directly, or opens your browser if the server asks you to sign in. Only add a server you trust: it names and describes its own tools.</p>
  ${footer('Connect')}`,{submit:async({name,url,token,header,clientId})=>{
    await began(await api('connections/server',{name,url,token,...(header&&{header}),...(clientId&&{clientId})}),name)
    return false
  }}))
const lines=text=>text.split('\n').map(line=>line.trim()).filter(Boolean)
on('own-program',()=>dialog('Run an MCP program',`
  ${field('name','Name','','required maxlength="60" autocomplete="off" autofocus')}
  ${field('program','Program','','required autocomplete="off" spellcheck="false" placeholder="npx"')}
  ${area('args','Arguments, one per line','','spellcheck="false" rows="3"')}
  ${area('env','Environment, one NAME=value per line','','spellcheck="false" rows="2"')}
  <p class="dialog-hint">The program runs on this computer with your own permissions, without a shell. Only add one you trust. Environment values are stored as secrets.</p>
  ${footer('Run and connect')}`,{submit:async({name,program,args,env})=>{
    const pairs=lines(env).map(line=>{
      const at=line.indexOf('=')
      return at<0?[line,'']:[line.slice(0,at),line.slice(at+1)]
    })
    await began(await api('connections/program',{name,program,args:lines(args),env:Object.fromEntries(pairs)}),name)
    return false
  }}))

// One connection

const riskText={read:'Runs without asking',write:'Asks first, unless the agent is set to Just do it',high:'Always asks first'}
const stateText={new:'New since you looked',changed:'Changed since you looked'}
const hired={none:'No access',read:'Read only',ask:'Changes, asks first'}
let shown=null
const toggle=(isOn,cmd,key,label)=>button('<i></i>',cmd,key,'switch',`role="switch" aria-checked="${isOn}" aria-label="${h(label)}" data-focus="${cmd}-${h(key)}"`)

function connectionPage(data,focus=''){
  const {connection,tools,agents:allowed,levels,problem}=data
  const c={...connection,who:allowed,levels}
  shown=data
  const trouble=problem||c.error
  const again=c.fields?.length?'Update credentials':'Sign in again'
  const people=all('agent').filter(a=>!a.archived&&mine(a)).map(a=>{
    const chosen=!levelOf(c,a)&&atHiring(c,a)
    return `<div>${levelSelect(c,a,a.name)}${chosen?`<small>Chosen for it at hiring: ${h(hired[chosen])}</small>`:''}</div>`
  }).join('')
  const list=tools.map(t=>`<div class="card stack">
    <div class="line"><strong>${h(t.tool)}</strong>${toggle(t.on,'conn-tool',t.name,t.tool)}</div>
    ${t.description?`<p class="prewrap">${h(t.description)}</p>`:'<p class="muted">No description.</p>'}
    <div class="line"><small>${h(riskText[t.risk])}${t.state?' · '+h(stateText[t.state]):''}</small>
      ${t.state&&t.on?button('Accept','conn-accept',t.name,'btn',`aria-label="Accept ${h(t.tool)}"`):''}</div></div>`).join('')
  const box=dialog(c.name,`
    <div class="line"><span class="pill" role="status">${h(status(c))}</span><small>${h(c.account||c.where||'')}</small></div>
    ${c.blocked?`<p>${h(offText())}</p>`:''}
    ${trouble?`<p role="alert">${h(trouble)}</p>`:''}
    ${c.sendOnly?`<p>This sign-in can only send. ${button('Add reading','conn-again','','link')}</p>`:''}
    ${c.accounts>1?(c.isDefault?`<p class="dialog-hint">Agents use this account unless you name another.</p>`:
      `<p class="dialog-hint">Another account is the default. ${button('Use this one by default','conn-default','','link')}</p>`):''}
    <div class="flex wrap">${c.blocked?'':button(icon('RefreshCw',14)+(c.status==='connected'?' Check':' Retry'),'conn-check','','quiet')}
      ${c.blocked||c.kind==='program'?'':button(again,'conn-again','',c.status==='needs_sign_in'?'primary':'quiet')}
      ${c.kind==='program'&&c.running?button('Stop','conn-stop','','quiet'):''}</div>
    ${c.kind==='program'&&!c.running?'<p class="dialog-hint">The program is not running. It starts when you press Check, or when you say yes to a call of an agent.</p>':''}
    <h3>How far each agent may go</h3>
    <p class="dialog-hint">Only in your own private chats and schedules. Changes follow the agent’s permission. Sending, deleting and paying always ask.</p>
    ${c.kind==='app'?'':'<p class="dialog-hint">Read gives only the tools this server marks as read only. That mark is its own word, so the first use of each asks you.</p>'}
    ${people||'<small>You have no agents in this workspace.</small>'}
    <h3>Tools</h3>
    ${list||'<small>No tools to show.</small>'}
    <footer class="line">${button('Disconnect','conn-disconnect','','quiet danger')}${button('Done','dismiss','','primary')}</footer>`,
    {width:520,form:false,cls:'tool-detail'})
  box.dataset.connection=c.id
  for(const el of box.querySelectorAll('[data-level]'))el.dataset.focus='level-'+el.dataset.level
  if(focus)$(`[data-focus="${CSS.escape(focus)}"]`,box)?.focus()
}
async function show(id){
  dialog('Connection','<p role="status">Reading the tool list…</p>',{form:false}).dataset.connection=id
  const data=await api('connections/'+id)
  if($(`#dialog[open] [data-connection="${CSS.escape(id)}"]`))connectionPage(data)
}
on('conn-open',show)
on('conn-retry',async id=>{
  await api(`connections/${id}/check`,{})
  await reload()
})
/** A change made on the open page. The page is drawn again with what the server says now. */
async function change(el,path,body){
  const box=el.closest('.dialog-body'), id=box.dataset.connection
  box.setAttribute('aria-busy','true')
  el.disabled=true
  try{
    const data=await api(`connections/${id}/${path}`,body)
    connected=null
    const next=data.tools?data:await api('connections/'+id)
    if(box.isConnected)connectionPage(next,el.dataset.focus)
    draw()
  }catch(error){
    // It changed since it was shown, so it is shown again before anyone accepts it.
    if(error.status===409&&box.isConnected)connectionPage(await api('connections/'+id),el.dataset.focus)
    throw error
  }finally{
    box.removeAttribute('aria-busy')
    el.disabled=false
  }
}
/** Switching a tool on accepts the definition on the page, and no other. */
const switched=(el,name,isOn)=>change(el,'tools',{name,on:isOn,...(isOn&&{pin:shown.tools.find(t=>t.name===name)?.pin})})
on('conn-tool',(name,el)=>switched(el,name,el.getAttribute('aria-checked')!=='true'))
on('conn-accept',(name,el)=>switched(el,name,true))
document.addEventListener('change',event=>{
  const el=event.target
  if(!el.dataset?.level||!el.closest('[data-connection]'))return
  el.dataset.focus='level-'+el.dataset.level
  change(el,'agents',levelBody(el.dataset.level,el.value)).catch(error=>toast(error.message))
})
on('conn-default',(_,el)=>change(el,'default',{}))
on('conn-check',(_,el)=>change(el,'check',{}))
on('conn-stop',(_,el)=>change(el,'stop',{}))
function again(c){
  if(!c.fields?.length)return api(`connections/${c.id}/reconnect`,{values:{}}).then(data=>began(data,c.name))
  dialog('Sign in to '+c.name+' again',c.fields.map(f=>input(f,true)).join('')+footer('Connect'),{submit:async data=>{
    await began(await api(`connections/${c.id}/reconnect`,{values:values(data,c.fields)}),c.name)
    return false
  }})
}
// From the connection's own page, or from a list elsewhere that names it.
on('conn-again',async id=>again(id?(await api('connections/'+id)).connection:shown.connection))
on('conn-reconnect',id=>again(connected.connections.find(c=>c.id===id)))
on('conn-disconnect',()=>{
  const c=shown.connection
  confirmAction('Disconnect '+c.name+'?','Its keys and sign-in are deleted from '+here()+', running calls stop and agents lose its tools.','Disconnect',async()=>{
    const done=await api(`connections/${c.id}/disconnect`,{})
    await reload()
    toast(done.revoked?`Disconnected. ${c.name} confirmed the access is gone.`:
      `Disconnected here. ${done.manage?'Remove the access at the vendor too: '+done.manage:'Remove the access at the vendor too if it lists Mercury.'}`)
  },true)
})