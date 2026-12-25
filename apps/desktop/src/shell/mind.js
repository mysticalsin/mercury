// The Mercury section. The shell draws its frame, list and tabs. React draws the body.
import {api} from './api.js'
import {s,afterDraw,draw,navigate} from './state.js'
import {$,button,empty,h,on,segment,selected,toast} from './ui.js'
import {icon} from './icons.js'
import {speechSetup} from './speech.js'
import {frame,mindViews} from './shell.js'

const aliases={graph:'insights'}
const resolveView=()=>{
  if(s.id==='graph'&&s.sub==='brain')return 'brain'
  if(s.id==='graph'&&s.sub==='ask')return 'ask'
  if(s.id==='graph'&&s.sub==='canvas')return 'canvas'
  if(s.id==='notes'&&s.sub==='vault')return 'vault'
  if(Object.hasOwn(mindViews,s.id))return s.id
  if(Object.hasOwn(aliases,s.id))return aliases[s.id]
  return 'brain'
}
export function mindPage() {
  const current=resolveView(), {label,tabs}=mindViews[current]
  let lastGroup=''
  const items=Object.entries(mindViews).map(([id,v])=>{
    let prefix=''
    if(v.group!==lastGroup){
      if(v.group==='_footer')prefix='<hr class="mind-nav-sep">'
      else if(v.group)prefix=`<div class="mind-nav-group">${h(v.group)}</div>`
      lastGroup=v.group
    }
    const badge=id==='automations'&&unread?`<small aria-label="${unread} alerts">${unread}</small>`:''
    return prefix+button(`${icon(v.icon)}<span class="clip">${h(v.label)}</span>${badge}`,
      'go','mind/'+id,'brain-nav-link'+selected(id===current),id===current?'aria-current="page"':'')
  }).join('')
  const list=`<nav class="brain-nav mind-grouped-nav" aria-label="Mercury mind" data-scroll="mind-nav">${items}</nav>`
  const route=key=>'mind/'+current+(key&&'/'+key)
  const tab=tabs?.some(([key])=>key===s.sub)?s.sub:''
  return frame(list,`<header class="library-title"><h1>${h(label)}</h1>${tabs?
    segment(tabs.map(([key,name])=>[route(key),name]),route(tab),'go',label):''}</header>
    <div class="mind" data-live="mind"></div>`,'mind-page')
}

const host={
  say:toast,
  alerts:showAlerts,
  speechSetup,
  go:route=>navigate('mind/'+route),
  open(id) {
    s.sub=id?'open:'+encodeURIComponent(id):''
    history.replaceState(null,'','#mind/'+resolveView()+(s.sub&&'/'+s.sub))
    show()
  }
}
let section=null, opening=null
function show() {
  let sub=''
  try {sub=decodeURIComponent(s.sub)} catch {} // A mistyped address opens the plain view.
  section.show(resolveView(),sub)
}
async function open(box) {
  opening=box
  box.innerHTML='<div class="load" role="status">Opening Mercury…</div>'
  try {
    const {mount}=await import('../mercury/main.tsx')
    if(!box.isConnected)return
    box.replaceChildren()
    section={box,...mount(box,host)}
    show()
  } catch(error) {
    console.warn(error)
    box.innerHTML=`<div class="load">${empty('WifiOff','Couldn’t open Mercury','Check that the local server is running.',button('Retry','mind-retry','','btn'))}</div>`
  } finally {opening=null}
}
// Files that failed once are not asked for again by an open page.
on('mind-retry',()=>location.reload())
afterDraw(()=>{
  if(s.ws && !watching && !window.mercuryCompanion) {
    watching=setInterval(checkAlerts,60000)
    checkAlerts()
  }
  const box=$('[data-live=mind]')
  if(section && section.box!==box) {
    section.close()
    section=null
  }
  if(!box)return
  if(section)show()
  else if(opening!==box && !box.hasChildNodes())open(box)
})

let unread=0, watching=0
const told=new Set()
async function checkAlerts() {
  try {showAlerts(await api('alerts'))}
  catch(error) {if(error.status===404)clearInterval(watching)}
}
function showAlerts({alerts,preferences,unreadCount}) {
  if(preferences.enabled && preferences.desktopNotifications && window.Notification?.permission==='granted')
    for(const alert of alerts.filter(a=>a.severity==='critical' && !told.has(a.id))) {
      told.add(alert.id)
      new Notification('Mercury: '+alert.title,{body:alert.detail})
    }
  if(unread===unreadCount)return
  unread=unreadCount
  if(s.page==='mind')draw()
}

// Notes, meetings and tasks in the search box, found by the vault's own index.
const kinds={note:['notes','FileText','Note'],meeting:['meetings','AudioLines','Meeting'],task:['tasks','ListChecks','Task'],
  orb:['automations','Repeat','Automation'],view:['canvas','Sparkles','Canvas']}
let hits={query:'',found:[]}, wanted='', finding=0, missing=false
export const vaultHits=query=>hits.query===query?hits.found:[]
export function searchVault(query) {
  clearTimeout(finding)
  wanted=query
  if(!query||missing)return
  finding=setTimeout(async()=>{
    try {
      const {results}=await api('search?q='+encodeURIComponent(query))
      if(query!==wanted)return
      hits={query,found:results.filter(r=>kinds[r.kind]).map(({kind,id,title})=>{
        const [page,glyph,label]=kinds[kind]
        return [title,'go','mind/'+page+(['note','meeting'].includes(kind)?'/open:'+encodeURIComponent(id):''),glyph,'',label]
      })}
      $('#dialog[open] .matches')?.updateMatches?.()
    } catch(error) {missing=error.status===404}
  },120)
}
