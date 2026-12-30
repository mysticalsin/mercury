import {floats,outside} from './native-host.js'
import {pruneDrafts,restoreDrafts,reconcileDrafts} from './session-drafts.js'
import {useZone} from './time.js'
import {api,root} from './api.js'
import {$,$$,announce,dismiss,fail,on,toast} from './ui.js'
import {morphChildren} from './morph.js'

export const s={
  session:null, archive:null, catalog:null, ws:null, objects:new Map(), byKind:new Map(), page:'agents', id:'', sub:'',
  pane:null, rail:'', previousPanel:'Agent', extra:[], paneThreads:{}, branch:null, float:'', notch:false, narrowList:false,
  drafts:new Map(), filters:{}, offline:false, busy:false, error:'', callbacks:[], renders:0
}
const workspaceCache=new Map()
const MAX_CACHED_WORKSPACES=4
let indexedRef=null, indexedLen=-1
export function rebuildIndex(ws=s.ws) {
  const objects=new Map()
  const byKind=new Map()
  const entries=ws?.entries || []
  for (const o of entries) {
    objects.set(o.id,o)
    let list=byKind.get(o.kind)
    if (!list) {list=[];byKind.set(o.kind,list)}
    list.push(o)
  }
  s.objects=objects
  s.byKind=byKind
  indexedRef=entries
  indexedLen=entries.length
}
export function applyDelta(ws, delta) {
  if (!ws || !delta || delta.full !== false) return ws
  const byId=new Map((ws.entries || []).map(o=>[o.id,o]))
  for (const item of (delta.upserted || [])) {
    if (item && item.id) byId.set(item.id, item)
  }
  const nextEntries=[]
  for (const id of (delta.ids || [])) {
    const found=byId.get(id)
    if (found) nextEntries.push(found)
  }
  ws.entries=nextEntries
  if (typeof delta.revision==='number') ws.revision=delta.revision
  if (typeof delta.userRevision==='number') ws.userRevision=delta.userRevision
  if (delta.inbox !== undefined) ws.inbox=delta.inbox
  if (delta.notch !== undefined) ws.notch=delta.notch
  if (delta.resting !== undefined) ws.resting=delta.resting
  if (s.ws===ws) rebuildIndex(ws)
  return ws
}
function rememberWorkspace(ws) {
  if (!ws?.id) return
  if (workspaceCache.has(ws.id)) workspaceCache.delete(ws.id)
  workspaceCache.set(ws.id, ws)
  if (workspaceCache.size > MAX_CACHED_WORKSPACES) {
    const oldest=workspaceCache.keys().next().value
    if (oldest) workspaceCache.delete(oldest)
  }
}
const localKey=()=> 'workspace-'+s.session.user.address
export const all=kind=>{
  const entries=s.ws?.entries
  if (!entries) return []
  if (entries!==indexedRef || entries.length!==indexedLen) rebuildIndex(s.ws)
  return s.byKind.get(kind) || []
}
export const get=id=>s.objects.get(id)
export const lead=()=>all('agent').find(a=>a.lead)
export const mine=obj=>obj?.owner===s.ws.actor
export const agents=()=>all('agent').filter(a=>!a.archived)
export const mainThread=id=>all('thread').find(t=>t.type==='main' && t.target===id)
export const runs=()=>all('job').filter(j=>!j.parentJob&&!j.planCheck)
// A shared run can be visible to many people. Only the current decision maker
// sees it in their attention count. The conversation still explains who can act.
export function needsAction(item){
  if(item.kind==='roomTask')return ['open','blocked'].includes(item.state)&&
    (item.assignee===s.ws.actor||(item.state==='blocked'&&mine(item)))
  if(item.kind==='todo')return item.available&&mine(item)&&item.state==='open'
  if(item.kind==='boardCard')return !['done','dropped'].includes(item.state)&&
    (item.state==='back'&&item.person===s.ws.actor||item.decide&&(mine(item)||mine(get(item.room))))
  if(['noteCheck','stillTrue','notice','decision','incoming'].includes(item.kind))return mine(item)
  if(item.decider&&item.decider.person!==s.ws.actor)return false
  if(item.kind==='workflowProposal')return item.state==='pending' && mine(get(item.room))
  return item.status==='waiting' && item.wait!=='sleep' && (item.wait==='room'?item.roomApprover===s.ws.actor:mine(item))
}
export const asleep=j=>j?.status==='waiting'&&j.wait==='sleep'
export const waiting=()=>s.ws?.inbox.ids.map(get).filter(item=>item&&needsAction(item))||[]
export const jobs=id=>runs().filter(j=>j.thread===id)
export const deferred=j=>j?.decision==='deferred'
export const active=j=>['queued','running','waiting'].includes(j?.status)
// An approval card of this agent, or of work it gave away, that waits for the person.
export const cardWaits=id=>all('job').some(j=>j.status==='waiting'&&j.wait==='approval'&&[j.agent,j.delegatedBy].includes(id))
export const taskTarget=j=>get(j?.thread)?.target || j?.agent
export const current=()=>get(s.id) || lead()
export const who=address=>s.ws.members.find(m=>m.address===address)?.name || address.split('@')[0]
export const path=()=>root(s.ws.id)
export const draft=id=>{
  if (!s.drafts.has(id)) s.drafts.set(id,{text:'',attachments:[],delegate:'',skill:'',handoff:''})
  return s.drafts.get(id)
}
let renderer, settingUp=false, epoch=0, checking=false, writing=0, pushed=false, nextPoll=0, lastUser=0, nextWelcomeCheck=0, held=0
export function afterDraw(fn) {s.callbacks.push(fn)}
// A React root lives in [data-live]. Morphing keeps its subtree, focus and scroll positions intact.
function paint(app,html) {
  const next=document.createElement('template')
  next.innerHTML=html
  const live=$('[data-live]',app)
  const slot=$('[data-live]',next.content)
  if(live && slot) {
    redrawAround(app,next.content,live,slot)
    return
  }
  if (live || !app.firstChild) {
    app.innerHTML=html
    return
  }
  morphChildren(app,next.content)
}
function redrawAround(old,next,live,slot) {
  if(old===live)return
  const kept=[...old.children].find(el=>el.contains(live))
  const nodes=[...next.childNodes], twin=nodes.find(el=>el.contains(slot)), at=nodes.indexOf(twin)
  for(const el of [...old.childNodes])if(el!==kept)el.remove()
  kept.before(...nodes.slice(0,at))
  kept.after(...nodes.slice(at+1))
  redrawAround(kept,twin,live,slot)
}
let roster
export function draw(reset=false) {
  if (!renderer) return
  const app=$('#app')
  const focus=app.contains(document.activeElement)?document.activeElement:null
  clearTimeout(held)
  // A date half typed is not painted over: the page follows once the field is left.
  if(focus?.dataset.typing&&!reset){held=setTimeout(draw,500);return}
  const selector=focus?.dataset.focus
  const surface=focus?.closest('[data-scroll]')?.dataset.scroll
  const key=focus?.dataset.cmd
  const value=focus?.dataset.key
  const start=focus?.selectionStart, end=focus?.selectionEnd
  // The list of agents can be hidden and shown again, and comes back where it was.
  const scroll=new Map(roster?[['roster',roster]]:[])
  for (const el of $$('[data-scroll]',app)) {
    const bottom=el.matches('[data-bottom]') && el.scrollTop+el.clientHeight>=el.scrollHeight-65
    scroll.set(el.dataset.scroll,[bottom?Infinity:el.scrollTop,el.scrollLeft])
  }
  roster=scroll.get('roster')
  $('#tip').hidden=true
  paint(app,renderer())
  s.renders++
  for (const el of $$('[data-scroll]',app)) {
    const prior=scroll.get(el.dataset.scroll)
    if (prior && !reset) {
      el.scrollTop=prior[0]===Infinity?el.scrollHeight:prior[0]
      el.scrollLeft=prior[1]
    } else if (el.hasAttribute('data-bottom')) el.scrollTop=el.scrollHeight
  }
  if (focus && !reset) {
    const next=selector?$$('[data-focus]',app).find(x=>x.dataset.focus===selector):
      key?$$('[data-cmd]',app).find(x=>x.dataset.cmd===key && x.dataset.key===value && x.closest('[data-scroll]')?.dataset.scroll===surface):null
    next?.focus({preventScroll:true})
    if (next && start!=null) next.setSelectionRange(start,end)
  }
  // Pages load their data here. Until the session has come, nobody knows whose window this is and where it runs.
  if(s.session)s.callbacks.forEach(fn=>fn())
}
// A notice on screen is read out by its own live region, so it is not announced a second time.
function tell(item,message) {
  document.dispatchEvent(new CustomEvent('job-state',{detail:item}))
  if(!$(`#alerts [data-notice="${item.id}"]`))announce(message)
}
function offline(state) {
  if (s.offline===state) return
  s.offline=state
  if(state)forgetPosture()
  draw()
  announce(state?'Offline. Your unsent text stays in this window.':'Reconnected')
}
async function fetchWorkspaceOrDelta(wid, previous) {
  if (previous && previous.id===wid && typeof previous.revision==='number' && previous.revision>0) {
    try {
      const resp=await api(root(wid)+'/delta?since='+previous.revision)
      if (resp && resp.full===false && Array.isArray(resp.upserted) && Array.isArray(resp.ids)) {
        return {delta:resp, data:null}
      }
      if (resp && resp.full===true && resp.workspace) {
        return {delta:null, data:resp.workspace}
      }
    } catch {
      // Fall back to full workspace snapshot if /delta is unsupported or unavailable.
    }
  }
  return {delta:null, data:await api(root(wid))}
}
async function install(wid, reset=false, background=false) {
  const generation=epoch
  const priorWs=s.ws
  const fetched=await fetchWorkspaceOrDelta(wid, priorWs)
  // A poll and the refresh following a command can overlap. A pending poll
  // must never suppress the command result before it reaches the UI.
  if(generation!==epoch)return
  const previous=s.ws
  let data=fetched.data
  let oldMap=null
  if (fetched.delta) {
    if (!previous || previous.id!==wid) return
    const rev=fetched.delta.revision, urev=fetched.delta.userRevision
    if (previous.revision>rev || (previous.revision===rev && previous.userRevision>urev)) return
    if (background && !s.offline && !s.error && previous.revision===rev && previous.userRevision===urev) return
    oldMap=new Map(previous.entries.map(o=>[o.id,o]))
    applyDelta(previous, fetched.delta)
    data=previous
  } else {
    if(previous && (previous.id!==wid || previous.revision>data.revision ||
       (previous.revision===data.revision && previous.userRevision>data.userRevision)))return
    // A poll can reach the server after an overlapping edit has already painted
    // the very same revision. Replacing its DOM here would interrupt a gesture.
    if(background && !s.offline && !s.error && previous?.revision===data.revision &&
       previous.userRevision===data.userRevision)return
    if (previous && previous.id===wid) oldMap=new Map(previous.entries.map(o=>[o.id,o]))
    s.ws=data
    rebuildIndex(data)
  }
  rememberWorkspace(data)
  useZone(data.personal.zone)
  s.extra=s.extra.filter(id=>get(id))
  if(!previous)restoreDrafts(s)
  reconcileDrafts(s,draw)
  s.offline=false
  s.error=''
  if (oldMap) {
    const changed=all('job').filter(j=>j.status!==oldMap.get(j.id)?.status || j.wait!==oldMap.get(j.id)?.wait)
    for (const j of changed) {
      tell(j,j.agentName+' '+(j.wait||j.status))
    }
    for(const item of all('roomTask')){
      const prior=oldMap.get(item.id)
      if(needsAction(item)&&(!prior||!needsAction(prior)||prior.nudges<item.nudges||prior.state!==item.state)){
        tell(item,'Room task · '+item.state)
      }
    }
    for(const item of all('todo')){
      const prior=oldMap.get(item.id)
      if(prior&&needsAction(item)&&!needsAction(prior)){
        tell(item,'A reminder is due')
      }
    }
    for(const check of all('noteCheck'))if(!oldMap.has(check.id)){
      tell(check,'Out-of-date note')
    }
    for(const p of all('workflowProposal'))if(!oldMap.has(p.id)&&needsAction(p)){
      tell(p,'Workflow proposal needs you')
    }
  }
  if(!s.ws.personal.notch)s.notch=false
  if (s.float && (!get(s.float) || get(s.float).archived || !s.ws.personal.dock)) s.float=''
  if(window.mercuryCompanion && !floats && !s.ws.personal.dock) {
    window.mercuryCompanion.close()
    return
  }
  draw(reset)
}
export async function refresh(includeSession=false, background=false) {
  const wid=s.ws?.id, generation=epoch
  if (includeSession) {
    const session=await api('session')
    if(generation!==epoch)return
    if(session.user.revision>=lastUser){
      s.session=session
      lastUser=session.user.revision
    }
  }
  if (wid && wid===s.ws?.id) await install(wid,false,background)
}
export async function action(op, data, {nonce,session=false,reload=true}={}) {
  const wid=s.ws.id, generation=epoch
  writing++
  try {
    const result=await api(path()+'/action/'+op,data,nonce)
    if(generation!==epoch)return result
    if (reload && s.ws?.id===wid) await refresh(session)
    return result
  } catch (err) {
    if(generation!==epoch)throw err
    if (err.status===409) await refresh()
    if (err.status===0) offline(true)
    throw err
  } finally {
    writing--
    settle()
  }
}
// The server announced a change. A command or check in flight reads it anyway,
// so wait for that instead of loading the same workspace twice.
export function changed() {
  pushed=true
  settle()
}
function settle() {
  if(!pushed||writing||checking)return
  pushed=false
  check()
}
export function preference(group, values) {
  const previous=Object.fromEntries(Object.keys(values).map(k=>[k,s.ws[group][k]]))
  return action('settings',{group,values,previous},{session:group==='personal'})
}
export function navigate(route) {
  dismiss()
  if(window.mercuryCompanion)return window.mercuryCompanion.open(route)
  const where='#'+route.replace(/^#/, '')
  if (location.hash===where) applyRoute()
  else location.hash=where
}
export function applyRoute() {
  dismiss()
  const [page,id='',sub='']=location.hash.slice(1).split('/')
  const changed=s.page!==page || s.id!==id
  s.page=page || 'agents'
  s.id=id
  s.sub=sub
  if (changed) {
    s.rail=''
    s.branch=null
    s.pane=null
    s.extra=[]
    s.paneThreads={}
  }
  s.float=''
  s.notch=false
  s.narrowList=false
  draw(true)
  $('#page')?.focus({preventScroll:true})
}
export function openJob(job) {
  if(job?.parentJob)job=get(job.parentJob)
  if(!job) return toast('This conversation is unavailable.',true)
  const t=get(job.thread)
  if (!t) return toast('This conversation is unavailable.',true)
  navigate(t.type==='page'&&get(t.page)?'pages/'+t.page:'agents/'+t.target+'/'+t.id)
  requestAnimationFrame(()=>requestAnimationFrame(()=>{
    const attr=job.kind==='roomTask'?'data-room-task':job.kind==='todo'?'data-todo':'data-job'
    const card=$('['+attr+'="'+job.id+'"]')
    card?.scrollIntoView({block:'center',behavior:matchMedia('(prefers-reduced-motion:reduce)').matches?'instant':'smooth'})
    card?.focus({preventScroll:true})
  }))
}
export async function switchWorkspace(wid, preserve=false) {
  settingUp=true
  const generation=++epoch
  window.dispatchEvent(new Event('workspace-changing'))
  const companion=window.mercuryCompanion
  dismiss()
  const cached=wid ? workspaceCache.get(wid) : null
  Object.assign(s,{ws:cached||null,objects:new Map(),byKind:new Map(),busy:!cached,filters:{},extra:[],paneThreads:{},pane:null,
    float:'',branch:null,rail:'',notch:false,drafts:companion?.drafts||new Map(),error:''})
  if (cached) {
    rebuildIndex(cached)
    if (!companion) restoreDrafts(s)
  }
  if (!preserve && !companion) history.replaceState(null,'','#agents')
  applyRoute()
  try {
    const session=await api('session')
    if(generation!==epoch)return
    s.session=session
    s.archive=session.archive
    pruneDrafts(session)
    lastUser=session.user.revision
    if(companion?.workspace && !s.session.workspaces.some(w=>w.id===companion.workspace))return companion.close()
    let selected
    try{selected=localStorage.getItem(localKey())}catch{}
    const key=companion?.workspace || [wid,selected].find(id=>s.session.workspaces.some(w=>w.id===id))
      ||s.session.workspaces[0]?.id
    if (key) {
      if(!companion)try{localStorage.setItem(localKey(),key)}catch{}
      await install(key,true)
    }
    if(generation===epoch)s.offline=false
  } catch (err) {
    if(generation===epoch){
      s.error=err.message
      s.offline=err.status===0
    }
  } finally {
    if(generation===epoch){
      settingUp=false
      s.busy=false
      draw(true)
    }
  }
}
async function checkWelcome(generation) {
  if(!s.session || s.error || performance.now()<nextWelcomeCheck)return
  nextWelcomeCheck=performance.now()+1500
  const session=await api('session')
  if(generation!==epoch)return
  if(session.workspaces.length)return switchWorkspace()
  const changed=JSON.stringify(s.session.invitations)!==JSON.stringify(session.invitations)
  s.session=session
  if(changed){
    draw()
    announce(session.invitations.length+' invitations')
  }
  offline(false)
}
let nextHiddenCheck=0, pollBackoffMs=1500, postureDue=0, postureAsked=0
// Asked again every minute: a hold, a lock or a broken audit record can come from another window.
async function refreshPosture(){
  const mine=++postureAsked
  postureDue=performance.now()+60000
  const res=await api('enterprise/posture').catch(()=>null)
  // An answer that a later question has overtaken can be about another tenant.
  if(mine!==postureAsked)return
  const known=res?.ok?res:null
  if(!known&&!s.posture)return
  s.posture=known
  draw()
}
// What was known about the last tenant, or before the server went away, is not said again.
function forgetPosture(){
  postureAsked++
  postureDue=0
  s.posture=null
}
async function check() {
  if(settingUp||checking||s.closed||s.ending)return
  if(document.hidden){
    if(performance.now()<nextHiddenCheck)return
    // Check session revocation even when desktop notices are off.
    nextHiddenCheck=performance.now()+(s.ws?.personal.banners||outside?4500:20000)
  }
  checking=true
  const generation=epoch
  try {
    if(!s.ws)return await checkWelcome(generation)
    const last=s.archive
    const res=await api(path()+'/revision')
    if (generation!==epoch) return
    pollBackoffMs=1500
    if(res.archive && s.archive===last && (last?.state!==res.archive.state || last?.id!==res.archive.id)){
      s.archive=res.archive
      window.dispatchEvent(new Event('export-status'))
    }
    if(res.listener&&res.listener!==s.session.local.id){
      delete s.filters.sessions
      await refresh(true)
    }else if(res.workspace!==s.ws.revision||res.user>lastUser||s.offline)await refresh(true,true)
    if(generation===epoch)offline(false)
    if(!document.hidden&&performance.now()>postureDue)void refreshPosture()
  } catch (err) {
    if (generation!==epoch) return
    pollBackoffMs=Math.min(30000, pollBackoffMs*2)
    if (err.status===404) await switchWorkspace(null, true)
    else if (err.status===0) offline(true)
    else fail(err)
  } finally {
    checking=false
    settle()
  }
}
// Polling covers a missing stream, and changes made by another local server.
function poll() {
  if(performance.now()<nextPoll)return
  nextPoll=performance.now()+(s.streaming?1500:pollBackoffMs)
  check()
}
export async function start(view) {
  renderer=view
  try {
    s.catalog=await api('catalog')
    await switchWorkspace(null,true)
    void refreshPosture()
  } catch (err) {s.error=err.message;draw()}
}
on('retry',()=>{pollBackoffMs=1500;return s.ws?check():start(renderer)})
on('go',navigate)
on('workspace',id=>switchWorkspace(id))
on('job',id=>openJob(get(id)))
on('pref',key=>{
  const [group,k,val]=key.split('|')
  const value=typeof s.ws[group][k]==='string'?val:JSON.parse(val)
  return preference(group,{[k]:value})
})
window.addEventListener('hashchange',applyRoute)
// The workspace was switched in the main window.
window.addEventListener('storage',event=>{
  if(floats && s.session && event.key===localKey() && event.newValue!==s.ws?.id)switchWorkspace(event.newValue)
})
async function reloadTenantSession() {
  const generation = ++epoch
  workspaceCache.clear()
  try {
    const session = await api('session')
    if (generation !== epoch) return
    s.session = session
    s.archive = session.archive
    lastUser = session.user.revision
    const nextWid = session.workspaces[0]?.id
    if (nextWid) {
      const data = await api(root(nextWid))
      if (generation !== epoch) return
      s.ws = data
      rebuildIndex(data)
      rememberWorkspace(data)
      useZone(data.personal.zone)
      s.offline = false
      s.error = ''
      draw(false)
    }
  } catch {
    // Fallback cleanly if tenant has no workspaces yet.
  }
}
window.addEventListener('online',()=>{pollBackoffMs=1500;return s.ws?check():start(renderer)})
window.addEventListener('offline',()=>offline(true))
window.addEventListener('mercury-posture-changed',()=>{void refreshPosture()})
window.addEventListener('mercury-tenant-switched',()=>{
  forgetPosture()
  draw()
  void reloadTenantSession()
  void refreshPosture()
})
document.addEventListener('visibilitychange',check)
setInterval(poll,500)
