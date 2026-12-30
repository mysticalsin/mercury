// What the Brain reads besides what a person saves in it: connected apps, those read live and
// those copied onto this Mac, and whether saved knowledge is searched by meaning too.
import {s,all,draw,action} from './state.js'
import {api} from './api.js'
import {icon} from './icons.js'
import {onServer} from '../place.ts'
import {h,button,dialog,footer,on,fire,toast,date,clock,confirmAction} from './ui.js'
import {here,offered} from '../place.ts'

let kept={wid:'',rows:null,error:'',loading:false,at:0}
const count=n=>n+' '+(n===1?'copy':'copies')
const signIn=/sign[- ]?in|reconnect|connect it again/i
const when=value=>value?'Last copy '+date(Date.parse(value))+' · '+clock(Date.parse(value)):'Not copied yet'

async function read(){
  const ask=address=>api(address).catch(()=>null)
  const [accounts,local,live]=await Promise.all([ask('oauth/providers'),offered('macApps')?ask('connectors'):{},ask('connections')])
  const rows=[]
  for(const p of accounts?.providers||[]){
    if(!p.connected)continue
    const lapsed=!!p.lastError&&signIn.test(p.lastError)
    rows.push({kind:'account',id:p.id,name:p.name,mode:'Copied',copies:p.syncedCount,lapsed,
      state:lapsed?'Sign-in ran out':p.lastError?'Needs attention':p.paused?'Paused':'Connected',
      detail:[when(p.lastSyncAt),count(p.syncedCount),p.lastError].filter(Boolean).join(' · ')})
  }
  for(const c of local?.connectors||[]){
    if(!c.syncedCount&&!c.enabled)continue
    rows.push({kind:'local',id:c.id,name:c.name,mode:'Copied',copies:c.syncedCount,gone:!c.enabled,
      state:!c.enabled?'Disconnected, copies kept':c.paused?'Paused':c.lastError?'Needs attention':'Connected',
      detail:[when(c.lastSyncedAt),count(c.syncedCount),c.lastError].filter(Boolean).join(' · ')})
  }
  for(const c of live?.connections||[]){
    const lapsed=c.status==='needs_sign_in'
    rows.push({kind:'live',id:c.id,name:c.name,mode:'Read live',lapsed,
      state:c.blocked?'Blocked':lapsed?'Sign-in ran out':c.status==='connected'?'Connected':'Can’t reach',
      detail:'Nothing is copied. An agent reads it when it needs to.'})
  }
  return {rows,error:accounts&&local&&live?'':'Some connections could not be read.'}
}
function load(){
  const wid=s.ws.id
  if(kept.loading||kept.wid===wid&&Date.now()-kept.at<15000)return
  kept={...kept,wid,loading:true,rows:kept.wid===wid?kept.rows:null}
  read().then(found=>{
    kept={wid,...found,loading:false,at:Date.now()}
    if(s.page==='brain'&&s.id==='sources')draw()
  })
}
function reload(){
  kept.at=0
  draw()
}
function row(item){
  const key=item.kind+'|'+item.id
  return `<div class="line wrap connected-source">
    ${icon('LayoutGrid')}<span class="fill"><b class="clip">${h(item.name)}</b><small>${h(item.detail)}</small></span>
    <span class="pill">${item.mode}</span><small>${h(item.state)}</small>
    ${item.lapsed?button('Reconnect','source-reconnect',key,'btn'):''}
    ${item.kind==='live'?button('Manage','go','settings/connections','quiet'):button(item.gone?'Remove copies':'Disconnect','source-unlink',key,'quiet danger')}
  </div>`
}
export function connectedApps(){
  load()
  const {rows,error}=kept
  return `<section class="stack connected-apps" aria-label="Connected apps"><h3>Connected apps</h3>
    ${rows===null?'<p role="status">Checking connections…</p>':
      rows.map(row).join('')||'<p class="upkeep-empty">No apps are connected.</p>'}
    ${error?`<p class="danger">${h(error)}</p>`:''}</section>`
}
const found=key=>{
  const [kind,id]=key.split('|')
  return kept.rows?.find(r=>r.kind===kind&&r.id===id)
}
on('source-reconnect',async key=>{
  const item=found(key)
  if(!item)return
  if(item.kind==='account'){
    const started=await api(`oauth/${encodeURIComponent(item.id)}/start`,{openBrowser:true})
    // A server opens no browser, so the person opens the vendor's page themselves.
    if(!started?.launchedBrowser&&/^https?:/i.test(started?.authorizeUrl||''))return dialog('Sign in to '+item.name,
      `<p class="dialog-hint">The sign-in opens in a new tab. Come back here when you are done.</p>
      <footer class="form-end">${button('Close','dismiss','','quiet')}<a class="btn" href="${h(started.authorizeUrl)}" target="_blank" rel="noopener noreferrer">Open sign-in page</a></footer>`,{form:false})
    toast('Finish signing in to '+item.name+' in your browser.')
    return reload()
  }
  // A live connection is signed in again by the screen that made it, which knows what it needs.
  fire('conn-again',item.id)
})
on('source-unlink',key=>{
  const item=found(key)
  if(!item)return
  if(item.gone)return confirmAction('Remove the copies from '+item.name+'?',`The ${count(item.copies)} on ${onServer()?'the server':'this Mac'} will be removed. The originals are not changed.`,
    'Remove copies',async()=>{
      await api(`connectors/${encodeURIComponent(item.id)}/disconnect`,{removeSyncedCopies:true})
      reload()
    },true)
  dialog('Disconnect '+item.name+'?',`<p class="dialog-hint">There ${item.copies===1?'is':'are'} ${count(item.copies)} of its content on ${onServer()?'the server':'this Mac'}. The account itself is not changed.</p>
    <label class="check"><input type="radio" name="copies" value="keep" checked>Keep the ${count(item.copies)}</label>
    <label class="check"><input type="radio" name="copies" value="remove">Remove the ${count(item.copies)}</label>
    ${footer('Disconnect')}`,{submit:async ({copies})=>{
      const remove=copies==='remove'
      await api(item.kind==='account'?`oauth/${encodeURIComponent(item.id)}/disconnect`:`connectors/${encodeURIComponent(item.id)}/disconnect`,
        item.kind==='account'?{purgeCopies:remove}:{removeSyncedCopies:remove})
      toast(remove?'Disconnected and removed the copies.':'Disconnected. The copies stay.')
      reload()
    }})
})

export function meaningLine(){
  const meaning=s.session?.capabilities?.meaningSearch
  if(meaning===undefined)return ''
  return meaning?'<p class="muted meaning-line">Agents search saved knowledge by words and by meaning, on this Mac.</p>':
    `<p class="muted meaning-line">Agents search saved knowledge by words only, because the on-device search model is not installed. ${button('Set up meaning search','search-model','','link')}</p>`
}
on('search-model',async()=>{
  const model=await api('search/model')
  if(model.installed){
    s.session.capabilities.meaningSearch=true
    return draw()
  }
  if(model.downloading){
    const done=Math.floor(100*model.receivedBytes/model.totalBytes)
    return toast('The search model is downloading: '+done+'% so far.')
  }
  if(model.bundled){
    return confirmAction('Use the included search model?',
      `${model.name} is included in the app, under the ${model.license} license, so nothing is downloaded. It runs on this Mac, and nothing you save is sent anywhere.`+
        (model.problem?' Last time: '+model.problem:''),
      'Use',async()=>{
        await api('search/model',{agreed:true})
        toast('Setting up meaning search.')
      })
  }
  confirmAction('Download the search model?',
    `${model.name} is ${(model.totalBytes/1000000).toFixed(0)} MB from ${model.source}, under the ${model.license} license. It runs on this Mac, and nothing you save is sent anywhere.`+
      (model.problem?' Last time: '+model.problem:''),
    'Download',async()=>{
      await api('search/model',{agreed:true})
      toast('Downloading the search model.')
    })
})

/** Who writes a description for a picture added to the Brain, and the person's say over it. */
export function pictureLine(){
  const found=s.session?.capabilities?.pictureModels
  if(!found)return ''
  if(found.local)return `<p class="muted meaning-line">Pictures you add are described by ${h(found.local)} on ${here()}, then wait in To review.</p>`
  if(!found.cloud)return '<p class="muted meaning-line">No model that can see pictures is set up, so pictures wait in To review without a description.</p>'
  const allowed=all('pictureChoice').some(choice=>choice.cloud)
  return `<p class="muted meaning-line">${allowed?
    `Pictures you add by hand from now on are sent to ${h(found.cloud)} to be described. Pictures from connected folders, and those already waiting, stay on this Mac.`:
    `Pictures wait in To review without a description. ${h(found.cloud)} can describe them, but it is not on this Mac. A yes covers only pictures you add by hand afterwards.`}
    ${button(allowed?'Stop sending pictures':'Allow it to describe my pictures','picture-cloud',allowed?'':'yes','link')}</p>`
}
on('picture-cloud',key=>action('brain.pictures',{cloud:key==='yes'}))
