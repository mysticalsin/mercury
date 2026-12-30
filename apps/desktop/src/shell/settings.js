import {ApiError} from './api.js'
import {calendarLinkSetting} from './calendar-link.js'
import {outside} from './native-host.js'
import {registerSettings} from './settings-search.js'
import './account-removal.js'
import {proofSetting} from './identity.js'
import {exportSetting} from './export-data.js'
import {backupSetting} from './backups.js'
import {recordSetting} from './actions.js'
import {s,lead,get,all,agents,path,mine} from './state.js'
import {serverPeople} from './server-people.js'
import {serverBackup} from './server-backup.js'
import {serverRestored} from './server-restored.js'
import {deciding} from './who-decides.js'
import {outsideSettings} from './outside-links.js'
import {working,frame,settingsMap,shownSettings,accents,appIcons,defaultAccent} from './shell.js'
import {supported as canDetach} from './companion.js'
import {pins} from './dock.js'
import {icon,face,mark} from './icons.js'
import {LANGUAGES,languageLabel,t as tr} from './i18n.js'
import {$,on,h,ib,button,menu,row,dialog,field,footer,disabled,toast,selected,select} from './ui.js'
import {block,setting,open,toggle,range,selectPref,choicesPref,change,imageInput,muted,ownersOnly} from './settings-ui.js'
import {talkSettings} from './talk.js'
import {displayChoice} from './screens.js'
import {can} from '../native.ts'
import './help.js'
import {workspaceSettings} from './people.js'
import {plans} from './providers.js'
import {lookOnce} from './models.js'
import {connected,connections} from './connections.js'
import {secrets} from './secrets.js'

import {browserData} from './reader.js'
import {cookieSites} from './agent-browser.js'
import {devices} from './devices.js'
import {notificationSettings} from './notifications.js'
import {activityBlock} from './activity.js'
import {allowedScripts} from './computer.js'
import {shortcutSettings} from './shortcuts.js'
import {notchSettings} from './notch.js'
import {hoverSettings} from './hover.js'
import {offered,onServer,runsTheCompany,sessionEnded} from '../place.ts'

// The lines that would not be true of a server.
const onAServer={
  profile:'Your details on this server.',
  devices:'Where you are signed in, your password and signing in on another device.',
  mercury:'Your chief of staff.',
  plans:'What your agents think with. Keys and models.'
}
const settingIcons={profile:'UserRound',appearance:'Palette',notifications:'Bell',devices:'Monitor',privacy:'Shield',mercury:'Mic',hover:'SlidersHorizontal',notch:'Monitor',plans:'Sparkles',run:'SlidersHorizontal',connected:'Plug',dock:'Laptop',workspace:'Building2',connections:'Plug',about:'CircleHelp',server:'Server',deciding:'BadgeCheck',secrets:'Lock'}
const description={
  profile:'Your details on this computer.',
  appearance:'How Mercury looks to you.',
  notifications:'When Mercury tells you something, and where. Agents keep working whatever you pick.',
  devices:'How your device starts, stays awake and updates.',
  privacy:'What your agents may do without asking, and your data.',
  mercury:'Your chief of staff, voice and shortcuts.',
  hover:'Control this Mac by asking. Off until you turn it on.',
  notch:'Mercury at the top of your screen, what it shows, on which displays, and how big.',
  plans:'What your agents think with. Available plans, keys and local models.',
  run:'Defaults for new agents, how many work at once, and how chats behave.',
  connected:'Other companies’ agents and your own AI apps. They only read and post where you add them.',
  dock:'Your agents along the edge of the screen, one click away, with a floating chat.',
  workspace:'Manage this workspace, teams and people.',
  deciding:'Which person or agent says yes to what, and who steps in.',
  connections:'The apps your agents work in, and the AI tools that read your Brain.',
  secrets:'Keys your agents may use without seeing them. Mercury puts a value in only when a call leaves for its address.',
  about:'What Mercury is made of.',
  server:'Who has an account here. Only you see this page.'
}
const hints={
  profile:'name timezone account photo title sign out tokens streak active days keyboard shortcuts', appearance:'look graphite harbor umber dusk light colour accent text icon size language rtl arabic hebrew',
  notifications:'sounds quiet pause banner count', devices:'permissions storage tidy folders brain files accessibility microphone screen recording startup update',
  privacy:'cookies analytics export backup restore browser delete account touch id password identity', notch:'width height cards feedback', mercury:'voice chief',
  hover:'computer control mac click type open apps volume automation permissions',
  plans:'api key claude codex opencode ollama google grok', run:'concurrency thinking effort chat enter steps links schedules calendar models',
  dock:'edge pins strip reply above', connected:'outside AI tools keys rooms', workspace:'invite roles team people member admin delete logo',
  connections:'mcp custom server import tools brain apps connect sign in key program directory',
  secrets:'secret key token password keychain api',
  about:'licences licenses open source third party components notices version',
  server:'people accounts switch off sign out new link lost password',
  deciding:'rules approval limit refund payment discount contract publishing away backup who decides'
}
function sidebar(id) {
  return `<div class="settings-menu" data-scroll="settings-menu">
    <label class="search-field">${icon('Search',16)}<input type="search" aria-label="Search settings" placeholder="Search settings" data-focus="settings-search" value="${h(s.filters.settingQuery)}"><kbd>/</kbd></label>
    ${Object.entries(shownSettings()).map(([group,items])=>`<section><small>${group}</small>${Object.entries(items).map(([key,label])=>
       button(icon(settingIcons[key],16)+h(tr(label)),'go','settings/'+key,'setting-link'+selected(key===id),`data-search="${h((label+' '+tr(label)+' '+hints[key]).toLowerCase())}" ${key===id?'aria-current="page"':''}`)).join('')}</section>`).join('')}
    <div class="setting-results" hidden></div></div>`
}
function appearance(){
  const p=s.ws.personal
  const looks=[['Graphite','Pitch black','#000000','#0c0c0e','#f5f5f5'],['Harbor','Cool slate','#0e131a','#171b23','#c7cedb'],['Umber','Warm greys','#14110e','#1c1815','#d2c9bc'],['Dusk','Violet dark','#100f16','#1b1821','#cec8d8'],['Light','Soft whites','#ebeae9','#fafaf9','#353535']]
  const themes=looks.map(([name,subtitle,bg,paper,ink])=>button(`<span class="preview-look" style="--paper:${paper};--frame:${bg};--ink:${ink};--sample:${appIcons[name]||'#333'}"><i></i><i></i><i></i><i></i></span><span>${name}</span><small>${subtitle}</small>`,
    'setting','personal|look|'+name,'look'+selected(p.look===name),`aria-label="${name}" aria-pressed="${name===p.look}"`)).join('')
  const colors=Object.entries(accents).map(([name,color])=>button(`<i style="background:${name==='Default'?defaultAccent[p.look]:color}"></i>`,'setting','personal|accent|'+name,'accent-swatch'+selected(p.accent===name),`aria-label="${name} accent" aria-pressed="${p.accent===name}"`)).join('')
  const icons=Object.entries(appIcons).map(([name,color])=>button(mark(35),'setting','personal|icon|'+name,'icon-swatch'+selected(p.icon===name),`aria-label="${name} app icon" aria-pressed="${p.icon===name}" style="--icon-bg:${color};--icon-fg:${name==='Graphite'?'#C7DF4E':'#16232A'};--icon-dot:${name==='Graphite'?'#FF9A62':'#e86f33'}"`)).join('')
  return block(tr('Look'),`<div class="look-row">${themes}</div>`,'','','looks')+
    block(tr('Color and text'),
      setting('Accent','Switches that are on, focus, and what’s live.',`<div class="swatches">${colors}</div>`)+
      setting('App icon',onServer()?'The mark beside the name of your workspace.':'In the local app while it runs.',`<div class="swatches">${icons}</div>`,'app-icon-row')+
      setting('Agent colors','Each agent in its own color, or tinted to the Look.',choicesPref('tinted','Agent colors',[[false,'Their own'],[true,'Tinted']]))+
      setting('Text size','Text and spacing across the app.',choicesPref('scale','Text size',[[90,'Smaller'],[100,'Default'],[110,'Larger'],[125,'Largest']]))+
      (p.language?setting(tr('Language'),'Main navigation and the names in Settings. Everything else stays in English. Arabic and Hebrew read right to left.',selectPref('language',tr('Language'),[['Automatic',languageLabel('Automatic')],...LANGUAGES.map(l=>[l.name,l.name===l.native?l.name:l.name+' · '+l.native])])):'')+
      (can('glass')?setting('Translucent window','Lets the desktop show faintly behind the top bar, rail, lists and foot bar. Always solid in the Light look and with Reduce Transparency.',toggle('glass','Translucent window')):'')+
      '<div class="type-sample">This is how text looks at this size. 0123456789</div>','','','colours')
}
function profile(){
  const p=s.ws.personal
  const name=p.name
  return block('About you',
    setting('Photo','PNG, JPEG or WebP. A large picture is made smaller.',`<div class="flex">${p.photo?`<img class="avatar" src="${h(p.photo)}" alt="">${ib('Trash2','Remove photo','setting','personal|photo|')}`:''}${button('Choose photo','photo','','btn')}</div>`)+
    setting('Name',name,open('Edit','profile-form'))+setting('What to call you',p.nickname||'Use your first name',open('Edit','profile-form'))+
    setting('Role',p.title||'Add a title',open('Edit','profile-form'))+setting('Time zone',p.zone,open('Edit','profile-form')))+
    activityBlock()+
    block('Account',setting(onServer()?'Signed in as':'Local identity',s.ws.actor,muted(onServer()?onServer().name:'Set by this computer'))+
      setting('Access',onServer()?'Your password and the devices that are signed in.':'Only you can use this session on this computer.',
        open(onServer()?'Devices':'Privacy','go',onServer()?'settings/devices':'settings/privacy',true))+
      setting('Sign out',onServer()?'Sign this browser out.':'Sign out of Mercury on this computer.',open('Sign out','end-here')))+
    shortcutSettings()
}
on('photo',()=>imageInput('photo'))
on('profile-form',()=>{
  const p=s.ws.personal
  dialog('Edit profile',field('name','Name',p.name,'required maxlength="80"')+
    field('nickname','What to call you',p.nickname,'maxlength="60"')+field('title','Role',p.title,'maxlength="80"')+
    select('zone','Time zone',['Automatic','UTC',...(Intl.supportedValuesOf?.('timeZone')||[])],p.zone)+footer(),{
      submit:values=>change('personal',values,Object.fromEntries(Object.keys(values).map(key=>[key,p[key]])))
    })
})
function dockSettings(){
  const p=s.ws.personal
  const list=pins()
  const sizes=Array.from({length:21},(_,i)=>60+5*i)
  if(!sizes.includes(p.dockSize))sizes.push(p.dockSize)
  const position=outside?choicesPref('dockPlace','Dock position',[['Screen','Above other apps'],['Window','In the window']]):p.dock&&canDetach?
    button((s.detached?'In the app window':'Above other apps')+icon('SquareArrowOutUpRight',14),s.detached?'attach-dock':'detach','','btn'):
    muted(p.dock?'Picture-in-Picture unavailable':'Dock off')
  return block('',
    setting('Show the agent dock','',toggle('dock','Show the agent dock'))+
    setting('Position','',position)+
    setting('Display',outside?'If a chosen display is unplugged, the dock moves to the display with the Mercury window.':'The dock stays in the app window. A floating chat can move to another display.',
      outside&&p.dockPlace!=='Window'?displayChoice('dockDisplay','Dock display',[['','With the Mercury window']]):muted(s.detached?'Floating chat open':'With the Mercury window'))+
    setting('Screen edge','',choicesPref('edge','Screen edge',['Left','Right']))+
    setting('Dock size','60 to 160%',selectPref('dockSize','Dock size',sizes.sort((a,b)=>a-b).map(v=>[v,v+'%'])))+
    setting('Hide when not in use','Move the pointer to the edge to show it.',toggle('hideDock','Hide when not in use'))+
    setting('Show a strip at the edge','It warms while an agent waits for you.',p.hideDock?toggle('strip','Show a strip at the edge'):
      muted('Off'),p.hideDock?'':'dimmed')+
    setting('Mark new replies','',toggle('dots','Mark new replies'))+
    setting('Show agents with new messages','',toggle('transient','Show agents with new messages')),'','','dock-controls')+
    block('Agents on the dock',`<div class="setting-row">${face(lead(),16)}<div class="fill"><h4>Mercury</h4><p>Always first</p></div>${muted('Pinned')}</div>`+
      (list.length?list.map((key,i)=>`<div class="setting-row">${face(get(key),26)}<div class="fill">${h(get(key).name)}</div>
        ${ib('ArrowUp','Move up','dock-up',key,'',16,disabled(!i))}${ib('ArrowDown','Move down','dock-down',key,'',16,disabled(i===list.length-1))}
        ${ib('PinOff','Remove from dock','dock-pin',key)}</div>`).join(''):setting('No other agents yet','Press + on the dock to add one.')),'each workspace has its own',ib('Plus','Add an agent to dock','dock-add'))+
    block('Position on edge',setting('Vertical position','Drag the dock or adjust with the arrow keys.',range('dockY','Position on edge',0,100)))
}
function runDefaults(){
  lookOnce()
  const w=s.ws.workspace, admin=s.ws.admin
  return block('Every new agent',
    setting('Thinks with','New agents start with this model. Change it for an individual agent in its own settings, or choose one just for a chat.',admin?selectPref('model','Thinks with',s.session.capabilities.models,'workspace'):ownersOnly(w.model))+
    setting('Effort','Auto uses the default limit. High considers more passages and allows longer local model replies.',admin?choicesPref('effort','Effort',['Auto','Low','Medium','High'],'workspace'):ownersOnly(w.effort)),
    'agents you have keep theirs')+
    block('How many at once',setting(onServer()?'On this server':'On this computer',onServer()?'Three tasks per person across the workspaces on this server.':'Three local tasks per person across the workspaces on this computer.',muted('3'))+
      (w.parallel<3?setting('Earlier workspace limit','This workspace uses at most '+w.parallel+' of those slots.',
        admin?button('Restore default','pref','workspace|parallel|3','btn'):ownersOnly(w.parallel)):''),
      '','','','Chats, schedules and work cards share these slots. Each local chat answers one message at a time. The oldest ready task starts when a slot opens.')+
    searchSettings()+
    block('In chats',setting('Send with',s.ws.personal.send==='Enter'?'Shift-Return starts a new line.':'Return starts a new line.',choicesPref('send','Send with',[['Enter','Enter','↵'],['Mod+Enter','⌘ Enter','⌘↵']]))+
      setting('Show steps','Open each answer’s steps by default.',toggle('steps','Show steps'))+
      setting('Open links in','The agent’s reader beside the chat, or your browser.',choicesPref('links','Open links in',['Mercury','Your browser'])))+
    block('Schedules',setting('In your calendar','Download a read-only copy of the next 60 days.',
      `<a class="quiet" href="/api/${path()}/schedules.ics" download>Export .ics</a>`,'','Clock3')+(offered('calendar')?calendarLinkSetting():''))
}
function searchSettings(){
  const steps=[[0,'Off'],[50,'Less'],[100,'Usual'],[200,'More']]
  const weight=(key,label,about)=>setting(label,about,choicesPref(key,label,steps))
  return block('Search and answers',weight('searchWords','Words','Sources that use the words you asked with.')+
    weight('searchMeaning','Meaning','Sources that say it in other words. It needs the search model.')+
    weight('searchAge','Newer first','What was said lately goes before what was said long ago.')+
    weight('searchOrigin','Where it comes from','Your website first, then your own words, then copies.'))
}
function browserSettings(){
  return [...agents(),...all('room')].map(item=>{
    const used=browserData(item.id)
    if(!item.lead&&!used)return ''
    const prefix=item.kind==='room'?'Room · ':''
    const status=used?.count?`${used.count} ${used.count===1?'page':'pages'} · ${used.hosts.join(', ')}`:can('browser')?'No pages read':'No cookies kept'
    return setting(item.name,prefix+status,
      used?.canClear?button('Clear history','browser-clear',item.id,'quiet'):'','','Globe')
  }).join('')
}
function privacy(){
  const policies=agents().filter(a=>a.permission==='Just do it'&&mine(a))
  const scripts=allowedScripts()
  return block('Always allowed',
    scripts+(policies.length||scripts?policies.map(a=>setting(a.name,'Private local writes',open('Ask me first','agent-permission',a.id+'|Ask me first'))).join(''):
      setting('Nothing yet','No automatic local saves are enabled. Review each proposal to save a page, a file, a draft or a suggested memory. If you allow automatic saves for a private agent, you can return to Ask me first here. Local permission changes affect future runs. Connected tools require a separate review for each call. Website checks follow the settings you choose.')),
    'local writes in private chats')+
    cookieSites()+
    block(can('browser')||!offered('agentBrowser')?'Pages read':'Agent browsers',browserSettings(),'each agent and room has separate history here, with no sign-ins')+
    block('Your data',(offered('appLock')&&can('confirm')?setting('Ask for Touch ID to open Mercury','When Mercury opens and after five minutes without you. A Mac without Touch ID asks for its password. The dock and notch windows stay open.',toggle('appLock','Ask for Touch ID to open Mercury')):'')+
      (onServer()?'':proofSetting())+exportSetting()+(offered('folderBackups')?backupSetting():'')+recordSetting()+
      setting('Analytics cookies','Mercury sets no tracking cookies.',muted('None'))+
      setting('Usage analytics',`Mercury has no analytics service. Your records and activity stay ${onServer()?'on the server':'on this computer'}.`,muted('Off')))+
    block('AI and your data',
      (runsTheCompany()?setting('On-device only','The switch that keeps your words away from cloud models is under Models and keys.',open('Open','go','settings/plans',true)):'')+
      (offered('assistants')||onServer()?setting('What your AI tools can read','A tool with a key reads what that key covers, including your notes if you chose them. Locked notes are never read.',open('Open','go','mind/connections/mcp',true)):''))+
    block('Danger zone',setting('Delete your account',onServer()?'Delete your account on this server, its private work and workspaces where you’re the only member.':'Delete this local account, its private work and workspaces where you’re the only member.',button('Delete account…','delete-account','','quiet danger')))
}
window.addEventListener('beforeunload',e=>{
  if(!s.closed && !sessionEnded() && s.ws?.personal.quitWarning && working().some(mine)){e.preventDefault();e.returnValue=true}
})
function mercury(){
  return block('Mercury',setting('Chief of staff','Your personal lead for this workspace.',open('Open','agent',lead().id,true))+
    setting('How Mercury works','Instructions, rules, effort and permissions.',open('Edit','agent-edit',lead().id))+
    setting('Setup','Choose models, apps and agents again. Nothing you have is removed.',open('Run setup again','setup-again')))+talkSettings()+
    block('Quick access',setting('At the edge of your screen','Keep Mercury in reach.',open('Agent dock','go','settings/dock',true))+
      (offered('notch')?setting('Work and decisions','See activity in the notch.',open('Notch','go','settings/notch',true)):''))
}
function about(){
  return block('About',setting('Version',__MERCURY_BUILD__?'Build '+__MERCURY_BUILD__:'',muted(__MERCURY_VERSION__))+setting('Licenses','The open source parts inside Mercury, and their license texts.',open('Show','licences')))
}
on('licences',async()=>{
  const reply=await fetch('/licences.txt')
  // A server without the file answers with a refusal, not with a list.
  if(!reply.ok)throw new ApiError('This copy of Mercury has no license list.',reply.status)
  dialog('Licenses',`<pre class="licences" tabindex="0">${h(await reply.text())}</pre>
    <footer class="form-end">${button('Close','dismiss','','quiet')}</footer>`,{form:false,width:680,showClose:false})
})
const pages={profile,appearance,notifications:notificationSettings,privacy,run:runDefaults,devices,mercury,hover:hoverSettings,notch:notchSettings,dock:dockSettings,workspace:()=>workspaceSettings()+outsideSettings(),plans,connected,connections,about,server:()=>serverRestored()+serverPeople()+serverBackup(),deciding,secrets}
registerSettings(pages)
export function settingsPage(){
  const shown=Object.values(shownSettings())
  const id=shown.some(group=>Object.hasOwn(group,s.id))?s.id:'profile'
  const title=shown.find(group=>group[id])[id]
  const content=pages[id]()
  const matches=[...content.matchAll(/<section class="setting-block [^"]*">(?:<div class="block-title"><h3>(.*?)<\/h3>)?/g)]
  const anchors=(matches.length>=4 && id!=='notch') || ['connected','connections'].includes(id)?
    `<nav aria-label="Sections" class="flex jump"><strong class="jump-title" aria-hidden="true">${h(title)}</strong>${matches.map(([,heading],i)=>heading?button(heading,'jump',i,'quiet'):'').join('')}</nav>`:''
  const action=id==='connected'?button('Add an outside agent','outside-form','','primary'):
    id==='connections'?button('Add an app','find-app','','primary'):''
  return frame(sidebar(id),`<div class="setting-scroll" data-scroll="settings-${id}"><article class="settings-page" data-section="${id}">
    <header><div class="line"><h1>${title}</h1>${action}</div><p>${h(onServer()&&onAServer[id]||description[id])}</p></header>${anchors}${content}</article></div>`,'settings')
}
