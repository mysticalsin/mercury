// The Mercury section. The shell draws its frame, list and tabs. React draws the body.
import {api} from './api.js'
import {s,all,get,action,afterDraw,draw,navigate,openJob} from './state.js'
import {$,button,dialog,empty,fire,h,on,segment,selected,toast} from './ui.js'
import {scheduleEditor} from './schedules.js'
import {taskForm} from './task-form.js'
import {scheduleWord} from './schedule-details.js'
import {icon} from './icons.js'
import {speechSetup} from './speech.js'
import {frame,mindViews,mindShown} from './shell.js'
import {offered,runsTheCompany} from '../place.ts'

const view=()=>mindShown().some(([key])=>key===s.id)?s.id:'notes'
export function mindPage() {
  const current=view(), {label}=mindViews[current]
  const tabs=mindViews[current].tabs?.filter(([key])=>(key!=='sign-in'||runsTheCompany())&&(!['style','shares'].includes(key)||offered('fieldGuide')))
  const list=`<nav class="brain-nav" aria-label="Mercury mind" data-scroll="mind-nav">${mindShown().map(([id,v])=>
    button(`${icon(v.icon)}<span class="clip">${h(v.label)}</span>${id==='automations'&&unread?`<small aria-label="${unread} alerts">${unread}</small>`:''}`,
      'go','mind/'+id,'brain-nav-link'+selected(id===current),id===current?'aria-current="page"':'')).join('')}</nav>`
  const route=key=>'mind/'+current+(key&&'/'+key)
  const tab=tabs?.some(([key])=>key===s.sub)?s.sub:''
  return frame(list,`<header class="library-title"><h1>Mercury</h1>${tabs?
    segment(tabs.map(([key,name])=>[route(key),name]),route(tab),'go',label):''}</header>
    <div class="mind" data-live="mind"></div>`,'mind-page')
}

const host={
  say:toast,
  alerts:showAlerts,
  speechSetup,
  // Every task, wherever it is written: the same list Today shows.
  tasks:async()=>(await action('tasks.list',{},{reload:false})).tasks,
  setTask:data=>action('tasks.set',{zone:Intl.DateTimeFormat().resolvedOptions().timeZone,...data}),
  openTodo:id=>openJob(get(id)),
  editTask:taskForm,
  // Automations lists the agents' schedules too, and can hand one of its own to an agent.
  schedules:()=>all('schedule').map(item=>({id:item.id,name:item.name,who:get(item.agent)?.name||'Unavailable agent',state:scheduleWord(item)})),
  openSchedule:id=>fire('schedule',id),
  handOver:({name,prompt,timing},done)=>scheduleEditor({name,prompt,timing,finish:done}),
  go:route=>navigate('mind/'+route),
  meeting:(op,data)=>action('meeting.'+op,data,{reload:['followup','share','unshare','link'].includes(op)}),
  openThread:(agent,thread)=>navigate('agents/'+agent+'/'+thread),
  openRecord:id=>navigate('brain/records/'+id),
  openKnowledge:source=>fire('knowledge',source),
  open(id) {
    s.sub=id?'open:'+encodeURIComponent(id):''
    history.replaceState(null,'','#mind/'+view()+(s.sub&&'/'+s.sub))
    show()
  }
}
let section=null, opening=null
function show() {
  let sub=''
  try {sub=decodeURIComponent(s.sub)} catch {} // A mistyped address opens the plain view.
  section.show(view(),sub)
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
    box.innerHTML=`<div class="load">${empty('WifiOff','Couldn’t open Mercury','Check that Mercury is running, then try again.',button('Retry','mind-retry','','btn'))}</div>`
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
      new Notification('Mercury: '+alert.title,{body:alert.detail,tag:'alert:'+alert.id})
    }
  if(unread===unreadCount)return
  unread=unreadCount
  if(s.page==='mind')draw()
}

// Notes, meetings and tasks in the search box, found by the vault's own index.
const kinds={note:['notes','FileText','Note'],meeting:['meetings','AudioLines','Meeting'],task:['tasks','ListChecks','Task'],
  orb:['automations','Repeat','Automation'],view:['graph/canvas','Network','Canvas'],canvas:['','Network','Canvas file'],knowledge:['','Brain','Brain']}
let hits={query:'',found:[]}, wanted='', finding=0, missing=false
export const vaultHits=query=>hits.query===query?hits.found:[]
// Whether the answer for exactly these words has come.
export const vaultSearched=query=>hits.query===query
on('canvas-read',id=>{
  const [title,,,,text]=hits.found.find(row=>row[1]==='canvas-read'&&row[2]===id)||[]
  if(title)dialog(title,`<p class="muted">Read only. This canvas is a file in your notes folder.</p><p style="white-space:pre-wrap;overflow-wrap:anywhere">${h(text)}</p>`,{form:false})
})
export function searchVault(query) {
  clearTimeout(finding)
  wanted=query
  if(!query||missing)return
  finding=setTimeout(async()=>{
    try {
      const {results}=await api('search?q='+encodeURIComponent(query))
      if(query!==wanted)return
      // A record of another workspace cannot be opened from here.
      hits={query,found:results.filter(r=>kinds[r.kind]&&(r.kind!=='knowledge'||get(r.id))).map(({kind,id,title,passage})=>{
        const [page,glyph,label]=kinds[kind]
        // A canvas drawn elsewhere has no page here: its words are shown to read.
        if(kind==='canvas')return [title,'canvas-read',id,glyph,passage||'',label]
        if(kind==='knowledge')return [title,'knowledge',id,glyph,passage||'',label]
        return [title,'go','mind/'+page+(['note','meeting'].includes(kind)?'/open:'+encodeURIComponent(id):''),glyph,'',label]
      })}
      $('#dialog[open] .matches')?.updateMatches?.()
    } catch(error) {missing=error.status===404}
  },120)
}
