import './phone.js'
import {movedAway,movedNote} from './company-send.js'
import {reading,discoveryStatus} from './discovery.js'
import {codingReading,codingStatus} from './coding-chats.js'
import './invitations.js'
import './report.js'
import {companyRows} from './company-connect.js'
import {atPosition} from './roster.js'
import {offered,onServer,runsTheCompany} from '../place.ts'
import {settingEntries} from './settings-search.js'
import {searchVault,vaultHits,vaultSearched} from './mind.js'
import {api,download} from './api.js'
import {s,action,all,runs,waiting,afterDraw,agents,lead,get,mainThread,navigate,switchWorkspace,draw} from './state.js'
import {$,$$,dialog,dismiss,footer,h,button,ib,field,area,row,menu,guard,on,fire,searchField,selected,empty} from './ui.js'
import {icon,mark,face} from './icons.js'
import {applyLanguage,t as tr} from './i18n.js'

export const accents={Default:'#ffffff',Iris:'#b4aaf9',Sky:'#98c1fa',Lagoon:'#88cae5',Orchid:'#d3a6ea',Rose:'#e7a9c1',Steel:'#b1bdd4'}
export const appIcons={Graphite:'#16232A',Paper:'#f5f5f4',Harbor:'#a4c2ec',Umber:'#c3a483',Dusk:'#c0b7f2',Sage:'#99bea2'}
const nav=[['Bot','Agents'],['LayoutDashboard','Canvas'],['Brain','Brain'],['Shapes','Artifacts'],['Store','Marketplace']]
export const destinations=nav.map(([,name])=>name)
// The person's own notes, meetings and tasks. Drawn by the React section in ../mercury.
export const mindViews={
  notes:{icon:'FileText',label:'Notes',tabs:[['','Notes'],['vault','Vault'],['style','Writing style']]},
  meetings:{icon:'AudioLines',label:'Meetings'},
  tasks:{icon:'ListChecks',label:'Tasks',tabs:[['','Tasks'],['today','Today']]},
  graph:{icon:'Network',label:'Mind graph',tabs:[['','Graph'],['brain','Living brain'],['ask','Ask'],['canvas','Canvas'],['recall','Recall']]},
  automations:{icon:'Repeat',label:'Automations',tabs:[['','Automations'],['alerts','Alerts']]},
  connections:{icon:'Plug',label:'Connections',tabs:[['','Apps'],['models','Models'],['sign-in','Sign-in setup'],['shares','Temporary shares']]},
  enterprise:{icon:'Building2',label:'Enterprise'}
}
// A server is the company itself, so it has no page for connecting to one.
export const mindShown=()=>Object.entries(mindViews).filter(([key])=>key!=='enterprise'||!onServer())
export const settingsMap={
  'You':{profile:'Profile',appearance:'Appearance',notifications:'Notifications',devices:'Devices',privacy:'Privacy'},
  'Agents':{mercury:'Mercury',hover:'Hover',notch:'Notch',plans:'Models and keys',run:'How agents run',connected:'Connected agents',dock:'Agent dock'},
  'Workspace':{workspace:'Workspace',deciding:'Who decides',server:'This server',connections:'Connections',secrets:'Secrets'},
  'Mercury':{about:'About'}
}
// What has no effect for this person here has no page.
const pageShown={
  hover:()=>offered('hover'),notch:()=>offered('notch'),plans:()=>runsTheCompany(),server:()=>!!onServer()?.owner
}
export const shownSettings=()=>Object.fromEntries(Object.entries(settingsMap).map(([group,items])=>
  [group,Object.fromEntries(Object.entries(items).filter(([key])=>pageShown[key]?.()??true))]))
export const defaultAccent={Graphite:'#ffffff',Dusk:'#c0b7f2',Light:'#242424',Harbor:'#a4c2ec',Umber:'#ece0d0'}
export function applyTheme(prefs) {
  const html=document.documentElement
  html.dataset.look=prefs.look
  html.dataset.tint=prefs.tinted
  applyLanguage(prefs.language||'English')
  const css=html.style
  css.setProperty('--scale',prefs.scale/100)
  css.setProperty('--accent',prefs.accent==='Default'?defaultAccent[prefs.look]:accents[prefs.accent])
  css.setProperty('--on-accent',prefs.look==='Light'&&prefs.accent==='Default'?'white':prefs.look==='Graphite'&&prefs.accent==='Default'?'#000000':'#171717')
  css.setProperty('--dock-space',prefs.dock && !prefs.hideDock?56*prefs.dockSize/100+'px':'0px')
  css.setProperty('--notch-space',prefs.notch&&offered('notch')?33*prefs.notchHeight/100+'px':'0px')
  css.setProperty('--list',s.ws.member.listWidth+'px')
  css.setProperty('--icon-bg',appIcons[prefs.icon]||appIcons.Graphite)
  css.setProperty('--icon-fg',prefs.icon==='Graphite'?'#C7DF4E':'#16232A')
  css.setProperty('--icon-dot',prefs.icon==='Graphite'?'#FF9A62':'#e86f33')
}
function profile() {
  const {photo,name}=s.ws.personal
  return photo?`<img class="avatar" alt="" src="${h(photo)}">`:`<span class="avatar">${h(name[0].toUpperCase())}</span>`
}
function workspaceButton() {
  const logo=s.ws.workspace.logo
  return button(`${logo?`<img src="${h(logo)}" class="logo" alt="">`:mark()}<span class="clip">${h(s.ws.name)}</span>${icon('ChevronDown',13)}`,'switcher','','workspace','aria-haspopup="menu"')
}
// Only a narrow window shows this button. There the list beside the page stays away until asked for.
// On a phone the rail stays away too, so there a page without a list has the button as well.
const listButton=listed=>ib('PanelLeft',listed?'Show the list':'Show the menu','narrow-list','',listed?'narrow-list':'phone-only',16,`aria-expanded="${!!s.narrowList}"`)
// A phone has no status bar and no command key, so these two stand in the header there and nowhere else.
function phoneButtons() {
  const count=waiting().length
  return button(icon('Inbox',18)+(count?`<small>${count}</small>`:''),'attention-list','all','ib phone-only phone-needs',`aria-label="${count?count+(count===1?' needs you':' need you'):'Needs you'}"`)+
    ib('Camera','Quick capture','phone-capture','','phone-only',18)
}
function top(listed) {
  return `<header class="top" data-tauri-drag-region="deep">${listButton(listed)}${workspaceButton()}${button(`${icon('Search',14)}<span class="clip">${h(tr('Search or ask Mercury'))}</span><kbd>⌘K</kbd>`,'search','','omni','aria-keyshortcuts="Meta+k Control+k"')}${s.offline?button(icon('WifiOff')+' Offline · Retry','retry','','btn danger'):''}${phoneButtons()}</header>`
}
function navigation() {
  return `<nav class="nav-rail" aria-label="Main">
    ${nav.map(([glyph,name])=>{
      const key=name.toLowerCase()
      const chosen=s.page===key || (key==='artifacts'&&s.page==='pages') || (key==='agents' && s.page==='rooms')
      return ib(glyph,tr(name),'go',key,selected(chosen),18,chosen?'aria-current="page"':'')
    }).join('')}
    ${ib('Waypoints',tr('Mercury mind'),'go','mind',selected(s.page==='mind'),18,s.page==='mind'?'aria-current="page"':'')}
    ${ib('Sun','Today','go','today',selected(s.page==='today'),18,s.page==='today'?'aria-current="page"':'')}
    ${ib('Factory','Factory','go','factory',selected(s.page==='factory'),18,s.page==='factory'?'aria-current="page"':'')}
    ${ib('GitBranch','Code','go','code',selected(s.page==='code'),18,s.page==='code'?'aria-current="page"':'')}
    <div class="fill"></div>
    ${ib('Bug',tr('Report a problem'),'support','','',17)}
    ${ib('Settings',tr('Settings'),'go','settings/profile',selected(s.page==='settings'),17)}
    ${button(profile(),'profile','','ib','aria-label="Your profile" data-tip="Your profile" aria-haspopup="menu"')}
  </nav>`
}
export function working() {
  return runs().filter(j=>['running','queued'].includes(j.status))
}
function postureBadge() {
  const p=s.posture
  const modeLabel=p?.deploymentMode==='on-prem'?'On-Prem Silo':p?.deploymentMode==='saas'?'SaaS Isolated':'Local · Air-Gapped'
  const tid=p?.tenant?.slug||p?.tenant?.id||'local'
  const chainValid=p?Boolean(p.auditChain?.valid):true
  const holds=p?.activeLegalHoldsCount||0
  const stateTag=holds>0?`<span class="warn">${holds} Hold${holds===1?'':'s'}</span>`:
    `<span class="${chainValid?'ok':'warn'}">${chainValid?'Audit ✓':'Audit !'}</span>`
  return button(`${icon('ShieldCheck',12)}<span>${h(modeLabel)}</span><span>·</span><span>${h(tid)}</span><span>·</span>${stateTag}`,'go','mind/enterprise','posture-pill','data-testid="shell-posture-badge" title="Open Enterprise Governance & WORM Compliance Audit Trail"')
}
function statusBar() {
  // Agents, not tasks: one agent with two tasks is one agent at work.
  const work=working(), wait=waiting(), count=new Set(work.map(j=>j.agent)).size+Number(!!reading())+Number(codingReading())
  return `<footer class="statusbar">${button(`<i class="dot ${count?'busy':''}"></i>${count} ${h(tr('working'))}`,'status','','quiet')}${wait.length?button(wait.length+' '+h(tr(wait.length===1?'needs you':'need you')),'go','canvas','quiet'):''}<span class="fill"></span>${postureBadge()}${s.detached?button('Return dock','attach-dock','','quiet'):''}</footer>`
}
export const frame=(list,main,cls='')=>`${list?`<aside class="side-list ${cls}-list">${list}</aside>`:''}<main class="frame ${cls}" tabindex="-1" id="page">${main}</main>`
export function shell(page,dock='') {
  const p=s.ws.personal
  applyTheme(p)
  $('#app').classList.toggle('show-list',!!s.narrowList)
  // Chats can be collapsed to no list at all, and still have one to show.
  const listed=page.includes('class="side-list')||['agents','rooms'].includes(s.page)
  return `<button class="skip" data-cmd="skip">Skip to content</button>${top(listed)}<div class="work-area">${navigation()}${page.replace(/<main [^>]*>/,open=>open+movedNote())}</div>${statusBar()}${dock}`
}
on('skip',()=>$('#page')?.focus())
on('narrow-list',()=>{s.narrowList=!s.narrowList;draw()})
document.addEventListener('keydown',e=>{
  if(e.key!=='Escape'||!s.narrowList||e.defaultPrevented||$('#dialog[open]')||$('#popover'))return
  e.preventDefault()
  s.narrowList=false
  draw()
  $('[data-cmd=narrow-list]')?.focus()
})

export function welcome() {
  if (s.error) return `<div class="load">${empty('WifiOff','Couldn’t open the workspace',s.error,button('Retry','retry','','btn'))}</div>`
  if (s.busy || !s.session) return '<div class="load" role="status">Opening your workspace…</div>'
  return `<main class="welcome"><section><div class="welcome-marks">${mark(48)}${face('orbit',48)}</div><h1>Welcome to Mercury</h1>
    <p>${onServer()?'Start with Mercury in a workspace of your own on '+h(onServer().name)+'.':'Start with Mercury in your own local workspace.'}</p>${button('Create a workspace','new-workspace','','primary')}
    ${s.session.invitations.length&&onServer()?button('View invitations','invites','','btn'):''}
    <small>${onServer()?'Your work is kept on the server.':'This copy stores data on this computer.'}</small>
    ${onServer()?'':`<small>To join somebody’s workspace, Mercury has to run on a server. ${button('How','hosting','','link')}</small>`}
    ${s.session.user.prefs.setup?button('Delete account…','delete-account','','quiet'):''}</section></main>`
}
// Notes belong to the notes folder, and on a server to the person, never to one workspace.
const sharedNotes=()=>onServer()?'Your notes, tasks and meetings are not separate: the same ones show in every workspace you use here.':
  'Notes, tasks and meetings are not separate: every workspace on this computer shows the same ones, and its agents can read them.'
on('new-workspace',()=>{
  dialog('Create a workspace',`${field('name','Workspace name','My Workspace','required maxlength="80" autofocus')}<p class="dialog-hint">A new workspace has its own agents, chats and files. ${sharedNotes()}</p>${footer('Create workspace')}`,{
    init:box=>$('input',box).select(),
    submit:async ({name})=>{
      const {id}=await api('workspaces',{name})
      await switchWorkspace(id)
    }
  })
})
on('switcher',async (_,el)=>{
  const session=await api('session'), companies=await companyRows()
  if (!el.isConnected) return
  s.session=session
  menu(el,`<small>${companies?'This Mac':'Workspaces'}</small>${session.workspaces.map(w=>row('Building2',w.name+(movedAway(w.id)?' (moved)':''),'workspace',w.id,w.id===s.ws.id?icon('Check'):'' )).join('')}<hr>
    ${row('Plus','New workspace','new-workspace')}${onServer()?row('Mail','Invitations','invites','',String(session.invitations.length)):row('Mail','Invite or join','hosting','','needs a server')}${companies}
    ${row('Settings','Workspace settings','go','settings/workspace')}
    <small>Notes, tasks and meetings are the same in every ${onServer()?'workspace of yours':'workspace on this computer'}.</small>`,{width:256})
})
on('status',(_,el)=>{
  const jobs=working().map(j=>row('Activity',j.agentName+' · '+j.status,'job',j.id)).join('')
  const history=(reading()?row('Search',discoveryStatus(),'find-agents'):'')+
    (codingReading()?row('Search',codingStatus(),'coding-chats'):'')
  menu(el,jobs+history||'<small>No agents working right now</small>'+row('LayoutDashboard','Open Canvas','go','canvas'),{above:true,width:250})
})
on('profile',(_,el)=>menu(el,`<small>${h(s.ws.actor)}</small>${row('UserRound',tr('Profile'),'go','settings/profile')}${row('Palette',tr('Appearance'),'go','settings/appearance')}${row('Laptop',tr('Agent dock'),'go','settings/dock')}${row('CircleHelp','Keyboard shortcuts','shortcuts')}`,{above:true}))
on('diagnostics',async ()=>{
  const {files}=await api('diagnostics')
  dialog('Save diagnostics',`<p class="dialog-hint">These files go into one zip on this computer. Nothing is sent. The logs say when something went wrong and where in Mercury’s code, not what you wrote. Look inside before you share it.</p>
    <div class="stack">${files.map(f=>`<div class="line"><span class="fill">${h(f.name)}</span><small>${Math.max(1,Math.ceil(f.size/1024))} KB</small></div>`).join('')}</div>
    <footer class="form-end">${button('Cancel','dismiss','','quiet')}<a class="primary" href="/api/diagnostics.zip" download>Save zip</a></footer>`,{form:false})
})
function searchable(q) {
  const targets=[
    ['Today','go','today','Sun'],
    ['Software Factory','go','factory','Factory','Factory slide showcase kanban telemetry pipeline'],
    ['Code & Worktrees','go','code','GitBranch','Parallel git worktrees diffs terminal Orca T3'],
    ['Recall context','factory-inspector','open','Sparkles','Hindsight 4-way recall reflect contradictions memory context'],
    ...destinations.map((v,i)=>[tr(v),'go',v.toLowerCase(),nav[i][0],...(tr(v)===v?[]:[v])]),
    ...mindShown().map(([k,v])=>[v.label,'go','mind/'+k,v.icon,'Mercury mind','Mercury mind']),
    ...Object.values(shownSettings()).flatMap(group=>Object.entries(group).map(([k,v])=>[tr(v),'go','settings/'+k,'Settings',...(tr(v)===v?[]:[v])])),
    ['New room','room-form','','Plus'],['New agent','hire','','Plus','Hire an agent'],
    ['Quick capture','phone-capture','','Camera'],['Report a problem','support','','CircleHelp'],['Run setup again','setup-again','','Sparkles'],
    ...(s.ws.admin?[['Rename workspace','go','settings/workspace','Building2']]:[]),
    ...(s.ws.admin&&onServer()?[['Invite people','invite','','UserPlus','Invite a teammate']]:[]),
    ...(offered('talk')?[['Talk to Mercury','go','settings/mercury','Mic','Voice input']]:[]),
    ['Add knowledge','brain-new','','Brain'],['New workspace','new-workspace','','Plus'],
    ['Keyboard shortcuts','shortcuts','','Command'],['Needs you','attention-list','all','Inbox'],
    // Settings are only listed for a typed word.
    ...(q?settingEntries(Object.values(shownSettings()).flatMap(Object.entries)):[]),
    ...agents().map(a=>[a.name,'agent',a.id,'Bot',a.title]),
    ...all('room').map(r=>[r.name,'agent',r.id,'UsersRound']),
    ...all('thread').filter(t=>t.type!=='main').map(t=>[t.type==='page'?'Page chat · '+(get(t.page)?.name||t.name):t.name,'show-thread',t.id,'MessageCircle']),
    ...all('artifact').map(a=>[a.name,'preview',a.id,'File',a.type]),
    ...all('knowledge').filter(k=>k.state==='approved' && get(k.source)?.enabled).map(k=>[k.title,'knowledge',k.id,'Brain',k.text]),
    ...all('roomTask').map(t=>[t.title,'room-task',t.id,'ListChecks',t.text]),
    ...all('todo').map(t=>[t.title,'task-chat',t.id,'ListChecks',t.text]),
    ...all('schedule').map(a=>[a.name,'schedule',a.id,'Repeat',a.prompt]),
    ...runs().reverse().map(j=>[j.prompt.slice(0,80),'job',j.id,'MessageCircle',j.prompt+' '+j.result])
  ]
  return targets
}
on('search',()=>{
  const box=dialog('Search or ask Mercury',searchField('Search or ask Mercury','autofocus name="term" maxlength="32000" aria-controls="search-matches" aria-describedby="match-count"')+
    '<div id="match-count" class="sr" role="status"></div><div id="search-matches" role="group" aria-label="Results and actions" class="matches"></div>',{
    cls:'palette',header:false,width:590,form:false
  })
  const input=$('input',box), list=$('.matches',box)
  function match(keep=false){
    const q=input.value.toLocaleLowerCase().trim()
    const targets=searchable(q)
    const found=targets.filter(([name,,,,context])=>(name+' '+(context||'')).toLocaleLowerCase().includes(q))
    const known=new Set(found.map(([,cmd,id])=>cmd+'|'+id))
    // How well the name fits decides, whatever kind of thing it is. Then matches on contents, and words in
    // chat messages last: the name shown for one of those is only the start of the message.
    const fit=([name,cmd])=>{
      const n=name.toLocaleLowerCase()
      if(cmd==='job')return 5
      return n===q?0:n.startsWith(q)?1:n.includes(' '+q)?2:n.includes(q)?3:4
    }
    const all=[...found,...vaultHits(q).filter(([,cmd,id])=>!known.has(cmd+'|'+id))]
    const matches=q?all.sort((a,b)=>fit(a)-fit(b)):all
    // The first match leads, so Enter opens it. Asking is the last row and stays in view.
    const html=matches.slice(0,40).map(([label,cmd,id,glyph,,hint])=>row(glyph,label,cmd,id,hint?'<small>'+h(hint)+'</small>':'')).join('')+
      (q?row('Sparkles','Ask Mercury about “'+input.value.slice(0,100)+'”','ask-search','<small>⌘↵</small>'):'')+
      (q&&!matches.length&&vaultSearched(q)?row('Brain','I did not find this. Add it to the Brain','brain-new',''):'')
    const status=$('#match-count',box)
    const message=(matches.length>40?'First 40 of ':'')+matches.length+(matches.length===1?' result':' results')+
      (q?(matches.length?'. Enter opens the first. Command Enter asks Mercury.':'. Enter asks Mercury.'):'. Use arrow keys to select an action.')
    if(status.textContent!==message)status.textContent=message
    if(keep&&list.rendered===html)return
    const active=keep&&$('button:focus',list)
    const top=list.scrollTop
    list.innerHTML=html
    list.rendered=html
    list.scrollTop=keep?top:0
    if(active){
      const next=$$('button',list).find(el=>el.dataset.cmd===active.dataset.cmd&&el.dataset.key===active.dataset.key)
      ;(next||input).focus()
    }
  }
  input.oninput=()=>{
    box.requestID=null
    match()
    searchVault(input.value.toLocaleLowerCase().trim())
  }
  list.updateMatches=()=>match(true)
  box.addEventListener('keydown',e=>{
    if(e.isComposing)return
    if(e.key==='Escape'){
      e.preventDefault()
      e.stopPropagation()
      dismiss()
      return
    }
    const options=$$('button',list), i=options.indexOf(document.activeElement)
    if(e.key==='Enter'&&(e.metaKey||e.ctrlKey)){e.preventDefault();guard(fire)('ask-search');return}
    if(e.key==='Enter' && i===-1){e.preventDefault();options[0]?.click()}
    if(['ArrowDown','ArrowUp'].includes(e.key)){
      e.preventDefault()
      const index=i+(e.key==='ArrowDown'?1:-1)
      if(index<0) input.focus()
      else options[index%options.length]?.focus()
    }
  })
  match()
})
afterDraw(() => $('#dialog[open] .matches')?.updateMatches?.())
on('ask-search',async ()=>{
  const box=$('#dialog.palette[open] .dialog-body')
  if(!box)return
  const input=$('[name=term]',box)
  if(box.getAttribute('aria-busy')==='true'||!input.value.trim())return
  const agent=lead(), target=mainThread(agent.id), wid=s.ws.id
  box.setAttribute('aria-busy','true')
  input.readOnly=true
  try{
    box.requestID ||= crypto.randomUUID()
    const job=await action('job.send',{thread:target.id,prompt:input.value.trim()},{nonce:box.requestID})
    if(box.isConnected&&s.ws?.id===wid){
      dismiss()
      await fire('job',job.id)
    }
  }finally{
    box.removeAttribute('aria-busy')
    input.readOnly=false
  }
})
document.addEventListener('keydown',e=>{
  if (!s.ws || s.busy || $('#dialog[open]') || e.defaultPrevented) return
  const mod=e.metaKey || e.ctrlKey
  if (!mod || e.altKey || e.shiftKey || (e.metaKey && e.ctrlKey) || e.isComposing) return
  const key=e.key.toLowerCase()
  const match={k:['search'],n:['phone-capture'],j:['hire'],',':['go','settings/profile'],'/':['shortcuts'],'\\':['toggle-list']}[key]
  const agent=/^[1-9]$/.test(key) && atPosition(Number(key))
  if (match || agent) {
    e.preventDefault()
    guard(fire)(...(match || ['agent',agent.id]))
  }
})
