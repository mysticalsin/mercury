import {s,action,agents,lead,all,get,navigate,afterDraw,draw,draft,mainThread,preference,path} from './state.js'
import * as mac from '../native.ts'
import {api} from './api.js'
import {findModels} from './models.js'
import {offerCodingChats,lookForCodingChats} from './coding-chats.js'
import {zoneNow} from './briefing.js'
import {signalDraft} from './companion.js'
import {permissions,words} from './native-settings.js'
import {icon,face} from './icons.js'
import {appMeta} from './apps.js'
import {enabledSite} from './websites.js'
import {companyProfile,readCompany,keepShown,saveTyped,typed,restoreTyped,facts} from './company.js'
import {$,$$,button,h,on,dialog,dismiss,field,area,checkbox,checked,guard,announce,searchField} from './ui.js'
import {here,offered,onServer,runsTheCompany} from '../place.ts'

const stages={
  you:['About you',aboutYou,'I am Mercury. First, who am I working for?'],
  website:['Your company',website,'Show me your company once, so you never have to explain it twice.'],
  learned:['Here is what I learned',learned,'Correct me where I am wrong. Your agents are told only what you keep.'],
  model:['How agents think',modelChoices,'Pick what I think with.'],
  // Only after another model was picked and set to read the pages, so nothing it writes goes unseen.
  again:['What that model learned',learned,'Another look, before any of it reaches your agents.'],
  apps:['Apps',apps,'Which apps do you work in?'],
  device:['Mac permissions',macAccess,'Each one is your choice, and macOS asks only when you press.'],
  agents:['Your first agents',recommendations,'These could take work off you from the first day.'],
  task:['Your first task',firstTask,'Here is something I can start with. Make it yours.']
}
let visit
// Where setup stopped is kept on this computer, for this person and workspace, until it ends.
const saveKey=()=>'setup-'+s.ws.actor+'/'+s.ws.id
function remember(){
  if(visit.repeat)return
  const {model,website,readSite,company,readWith,reread,task,steps,index}=visit
  try{localStorage.setItem(saveKey(),JSON.stringify({step:steps[index],model,website,readSite,company,readWith,reread,task,
    you:visit.you,typed:typed(),
    apps:[...visit.apps],work:[...visit.work],templates:[...visit.templates]}))}catch{}
}
function forget(){
  try{localStorage.removeItem(saveKey())}catch{}
}
function saved(){
  try{return JSON.parse(localStorage.getItem(saveKey()))||{}}catch{return {}}
}
const savedApps=()=>s.ws.member.apps?.length?s.ws.member.apps:all('welcome')[0]?.apps||[]
function begin(repeat=false){
  const initial=lead(), past=repeat?{}:saved()
  // Someone who joins a workspace is not asked about its website, and sees what was learned if anything was.
  const shown={website:s.ws.admin,learned:s.ws.admin||facts().length>0,again:past.reread===true,device:mac.can('permissions')}
  const steps=Object.keys(stages).filter(k=>shown[k]??true)
  const listed=(list,all)=>new Set((Array.isArray(list)?list:[]).filter(name=>all.some(x=>x.name===name)))
  visit={workspace:s.ws.id,repeat,leadVersion:initial.version,
    model:typeof past.model==='string'?past.model:initial.model,
    previousSite:s.ws.workspace.website,website:typeof past.website==='string'?past.website:'',readSite:past.readSite===true,
    company:typeof past.company==='string'?past.company:null,
    // The model the website pages were last noted with, once they were asked to be read.
    readWith:typeof past.readWith==='string'?past.readWith:null,
    reread:past.reread===true,
    missing:[],
    // A repeat starts with the apps chosen before. Setup from before they were kept left them on its card.
    apps:listed(repeat?savedApps():past.apps,s.catalog.apps),templates:listed(past.templates,s.catalog.agents),
    work:listed(past.work,s.catalog.agents.map(a=>({name:a.group}))),
    // Null until the person edits it, so the suggestion follows their choices.
    task:typeof past.task==='string'?past.task:null,
    // What is in the name fields, saved or not.
    you:{...past.you},
    steps,index:Math.max(0,steps.indexOf(past.step))}
  restoreTyped(past.typed)
  show()
}
// Typing on the company card is kept like the rest.
document.addEventListener('company-typed',()=>{if(visit&&$('#dialog.first-run[open]'))remember()})
// What is typed is kept at once, so Back and a reload do not lose it. No step here asks for a key.
function keep(step,box){
  const f=box.elements
  if(step==='you')visit.you={name:f.name.value,nickname:f.nickname.value,title:f.title.value}
  if(step==='website')Object.assign(visit,{company:f.company.value,website:f.website.value,readSite:!!f.readSite?.checked})
  if(step==='model')visit.model=f.model.value
  remember()
}
on('setup-again',()=>begin(true))
window.addEventListener('workspace-changing',()=>{visit=null})
afterDraw(()=>{
  const onEnterprise=(s.page==='mind'&&s.id==='enterprise')||/^#mind\/enterprise(\/|$)/.test(location.hash)
  if(!s.ws||s.busy||window.mercuryCompanion||onEnterprise)return
  // The coding chats have the dialog for a moment. Setup comes back when it closes.
  if(visit?.aside&&$('#dialog[open]'))return
  // Asked for again from Settings: it ends when its dialog closes, and nothing reopens it.
  if(visit?.repeat){
    if(!visit.saving&&(visit.workspace!==s.ws.id||!$('#dialog.first-run[open]')))visit=null
    return
  }
  if(s.ws.personal.setup){
    forget()
    if($('#dialog.first-run[open]'))dismiss()
    visit=null
    return
  }
  if(visit&&!s.ws.admin&&visit.steps.includes('website')&&!visit.saving){
    if($('#dialog.first-run[open]'))dismiss()
    visit=null
  }
  if(!$('#dialog[open]')&&!visit?.saving){
    if(visit?.workspace===s.ws.id)show()
    else begin()
  }
})
const onComputer=name=>/^(Ollama|LM Studio) · /.test(name)
const builtIn='Local tools'
// A name never says where a model runs, so only the provider's own answer does.
function about(name){
  if(name===builtIn)return 'No AI model. Searches your notes, fills in drafts and saves files with commands that start with /.'
  const from=onComputer(name)?name.split(' · ')[0]:''
  if(s.session.capabilities.onDevice?.includes(name))return 'A model on '+here()+(from?', offered by '+from:'')+'.'
  if(from)return 'A model from '+from+'. It is not confirmed to run on '+here()+', so your words may leave it.'
  return 'A model you set up with your own key or server. Your words may leave '+here()+', and the provider may bill '+(onServer()?'the company':'you')+'.'
}
function chosenModel(){
  const models=s.session.capabilities.models
  return models.includes(visit.model)?visit.model:models.includes(lead().model)?lead().model:models[0]
}
function modelChoices(){
  const models=s.session.capabilities.models
  const pick=chosenModel()
  const choice=name=>`<label class="first-choice">
    <input type="radio" name="model" value="${h(name)}" aria-label="${h(name)}" ${checked(name===pick)}>
    <span>${h(name)}<small data-about="${h(name)}">${h(about(name))}</small></span><small class="first-state">Ready</small></label>`
  return `<p>Mercury and your first agents use this. You can change it for each agent later.</p>
    <div class="first-scroll" role="radiogroup" aria-label="How agents think">${models.map(choice).join('')}</div>
    ${models.length>1?'':offered('localModels')?'<small>For an AI model on this computer, open Ollama or LM Studio, add a model and press Check again. You can add your own API key later in Settings, Models and keys.</small>':
      runsTheCompany()?'<small>You add AI models for everybody in Settings, Models and keys.</small>':'<small>The owner of the server adds the AI models.</small>'}
    ${visit.readWith===null?'':'<small>If you pick another model, I read your website pages again with it.</small>'}
    <div class="line"><small role="status" class="fill">Checking downloads nothing.</small>${button('Check again','setup-check-models','','quiet')}</div>`
}
function givenName(){
  const name=s.ws.personal.name||''
  return name==='You'||name===s.ws.actor.split('@')[0]?'':name
}
function aboutYou(){
  const {nickname='',title=''}=s.ws.personal
  const you=visit.you
  return `${field('name','Your name',you.name??givenName(),'autofocus maxlength="80" autocomplete="name"')}
    ${field('nickname','What should your agents call you?',you.nickname??nickname,'maxlength="60" autocomplete="nickname"')}
    ${field('title','Your role',you.title??title,'maxlength="80" autocomplete="organization-title" placeholder="Founder, sales lead, designer"')}
    <details class="first-private"><summary>${onServer()?'What stays private':'What stays on this Mac'}</summary>${onServer()?onTheServer():thisComputer()}</details>`
}
function onTheServer(){
  return `<p>Your notes, chats and agents are kept on the server of ${h(onServer().name)}. Whoever runs that machine can read what is on it, except locked notes.</p>
    <p>Mercury has no analytics. Words leave the server only for the AI model, the apps you connect and the websites you have read.</p>`
}
function thisComputer(){
  const off=(name,why)=>`<div class="first-choice" data-off="${h(name)}"><span>${h(name)}<small>${h(why)}</small></span>
    <small class="first-state">Off</small></div>`
  const computerOff=!agents().some(a=>a.tools.includes('Computer'))
  return `<p>Nothing has been read yet. Your notes are ordinary files in <code data-notes>your Mercury folder</code>.</p>
    <p>Chats, agents and settings are also kept on ${here()}. Mercury has no analytics.</p>
    <p>Words leave ${here()} only if you use a cloud model, have a website read, connect an app or let an agent browse.</p>
    <p data-offline hidden></p>
    <div class="first-scroll">
    ${off('Hover','Clicks and types in other apps for you. Only you can turn it on, in Settings, Hover.')}
    ${off('Dictation','Listens only after you press the microphone in a chat, and asks before downloading a speech model.')}
    ${computerOff?off('Changing files','An agent changes files on this Mac only if you tick that for it, and asks you each time. Setup never ticks it.'):''}</div>`
}
function macAccess(){
  return `<p>Each one is optional. macOS asks only when you press its button, and you can go on without any.</p>
    <div class="first-scroll">${permissions.map(([key,glyph,name,why])=>`<div class="first-choice" data-permission="${key}">
      <span class="symbol">${icon(glyph,17)}</span><span><span data-name>${h(name)}</span><small>${h(why)}</small></span>
      <small class="first-state" role="status">Checking…</small>
      ${button('Allow','setup-allow',key,'btn',`aria-label="Allow for ${h(name)}" hidden`)}</div>`).join('')}</div>
    <small role="status" data-missing></small>
    <small>You can change these later in Settings, Devices.</small>`
}
function kindsOfWork(){
  const groups=[...new Set(s.catalog.agents.map(a=>a.group))]
  return `<div class="first-kinds" role="group" aria-label="Kinds of work">${groups.map(group=>`<label>
    <input type="checkbox" name="work" value="${h(group)}" ${checked(visit.work.has(group))}>${h(group)}</label>`).join('')}</div>`
}
// The first suggestion for each kind of work: a sentence for a model, a fill-in draft without one.
const starters={
  'Operations':['Help me plan this week. Ask me what is due.','Plan for this week | First: \nThen: \nLater: '],
  'Sales and growth':['Write a short follow-up to a client. Ask me who it is and what we agreed.','Client follow-up | Thank you for your time. Next steps: '],
  'Making things':['Draft a short announcement. Ask me what is new and who it is for.','Announcement | What is new: \nWho it is for: '],
  'Engineering and data':['Turn my notes into a task list. Ask me for the notes.','Task list | To do: \nOwner: \nDue: '],
  'Money':['Write a polite payment reminder. Ask me the client, amount and due date.','Payment reminder | Our invoice is past its due date. Please tell us when to expect payment.'],
  'People and support':['Write a reply to a question. Ask me what was asked.','Reply | Thank you for your question. Here is what we know: ']
}
function suggested(){
  const [sentence,form]=starters[[...visit.work][0]]||
    ['Help me write a short note to my team. Ask me what it is about.','Note to my team | What I want you to know: ']
  return chosenModel()===builtIn?'/draft '+form:sentence
}
function firstTask(){
  const missing=[
    chosenModel()===builtIn?'No AI model is chosen, so this is a draft you fill in yourself.':'',
    visit.apps.size?'Choosing '+[...visit.apps].join(', ')+' here connects nothing. Nothing there can be read yet.':'',
    visit.missing.length?'Not allowed yet: '+visit.missing.join(', ')+'. Settings, Devices turns them on.':'',
    'No files or notes are attached. Add them with + in the chat.'
  ].filter(Boolean)
  return `<p>Edit this to fit. Nothing is sent: it waits in your chat with Mercury until you press Send.</p>
    ${area('task','Your first task',visit.task??suggested(),'rows="4" maxlength="2000" autofocus')}
    <div><strong id="first-missing">Still missing</strong>
      <ul aria-labelledby="first-missing">${missing.map(line=>`<li>${h(line)}</li>`).join('')}</ul></div>`
}
const companyName=()=>visit.company??facts().find(f=>f.field==='name')?.text??''
function website(){
  return `<p>Everyone in ${h(s.ws.name)} can see the address.</p>
    ${field('company','Company name',companyName(),'maxlength="300" autocomplete="organization"')}
    ${field('website','Company website',visit.website||visit.previousSite,'type="url" autofocus maxlength="1024" autocomplete="off" placeholder="https://example.org"')}
    ${visit.repeat?'<small>Saving changes only the address. To read its pages, use Add knowledge in Brain.</small>':`<div class="first-site">
      ${checkbox('readSite','Read up to 20 public pages once and add them to this workspace for review',visit.readSite)}
      <small role="status"></small>
    </div>
    <small>Reading starts when you press Continue. You can also set your website later in Workspace settings.</small>`}`
}
function learned(){
  return (s.ws.admin?'<p>Continue keeps the new lines, so agents are told them. Skip for now leaves them out.</p>':'')+
    companyProfile(visit.readWith??chosenModel())
}
function apps(){
  return `<p>I’ll use your choices to suggest agents. No account will be connected.</p>
    ${searchField('Find an app','autofocus')}
    <div class="first-scroll first-apps">
    ${s.catalog.apps.map(app=>`<label class="first-choice" data-app="${h(app.name.toLowerCase())}">
      ${appMeta(app).badge}<span>${h(app.name)}</span>
      <input type="checkbox" name="apps" value="${h(app.name)}" ${checked(visit.apps.has(app.name))}></label>`).join('')}
      <p hidden>No matching apps</p>
    </div><small role="status" data-count></small>`
}
function recommendations(){
  // Use declared catalog associations (direct app names and shared app kinds). Do not infer anything from device data.
  const available=s.catalog.agents.filter(a=>!agents().some(b=>b.template===a.name||b.name.toLowerCase()===a.name.toLowerCase()))
  const appKinds=new Map(s.catalog.apps.map(a=>[a.name,Array.isArray(a.kinds)?a.kinds:[]]))
  const chosen=[...visit.apps]
  const choices=available.map(spec=>{
    const kinds=new Set(Array.isArray(spec.kinds)?spec.kinds:[])
    const uses=chosen.filter(app=>spec.apps.includes(app)||(appKinds.get(app)||[]).some(k=>kinds.has(k)))
    return {spec,uses,fits:visit.work.has(spec.group)}
  }).sort((a,b)=>b.fits-a.fits||b.uses.length-a.uses.length)
  return `<p>${choices.some(x=>x.fits)?'Agents for your kinds of work appear first.':choices.some(x=>x.uses.length)?'Agents that work with your apps appear first.':'These are starting points from Marketplace.'}
    Choose up to five private agents to join you. They can use ${offered('folders')?'your local files and Brain':'your Brain'}. They cannot use your apps until you allow it.</p>
    ${kindsOfWork()}
    <div class="first-scroll" role="group" aria-label="Suggested agents">${choices.map(({spec,uses,fits})=>`
      <label class="first-choice">
        ${face(spec,28)}<span>${h(spec.name)}<small>${h(spec.purpose)}</small>
          ${fits?'<small class="app-match">Suggested for your work</small>':''}
          ${uses.length?`<small class="app-match">Uses ${h(uses.join(', '))}</small>`:''}
          ${fits||uses.length?'':'<small class="app-match">A general starting point</small>'}</span>
        <input type="checkbox" aria-label="${h(spec.name)}" name="templates" value="${h(spec.name)}" ${checked(visit.templates.has(spec.name))}>
      </label>`).join('')||'<p>All listed agents are already here.</p>'}</div>
    <small role="status" data-count></small>
    <div data-coding>${codingOffer()}</div>
    ${visit.website?`<small>${visit.readSite?'Read for review':'Save address only'} · ${h(visit.website)}</small>`:''}`
}

// Said only where there are chats to read. Nothing in them is opened before the yes in their own dialog.
function codingOffer(){
  const chats=visit.coding
  return chats?`<div class="line"><small class="fill">This Mac keeps ${chats===1?'1 recent chat':chats+' recent chats'} of coding assistants. Your messages in them can suggest more agents. Nothing has been opened.</small>
    ${button('See what they suggest','setup-coding-chats','','quiet')}</div>`:''
}
async function findCodingChats(box){
  const active=visit
  if(active.coding===undefined){
    active.coding=0
    // Where nothing can be looked for, nothing is said.
    active.coding=(await lookForCodingChats().catch(()=>null))?.chats||0
  }
  const out=$('[data-coding]',box)
  if(visit===active&&out)out.innerHTML=codingOffer()
}
on('setup-coding-chats',async()=>{
  const active=visit
  active.aside=true
  // After the closing dialog has been emptied, and only if nothing else was opened meanwhile.
  $('#dialog').addEventListener('close',()=>setTimeout(()=>{
    if(visit!==active||$('#dialog[open]'))return
    active.aside=false
    show()
  }),{once:true})
  await offerCodingChats()
})

function updateList(box,field,limit){
  const selected=visit[field]
  for(const input of $$('input[type=checkbox]',box)){
    input.checked=selected.has(input.value)
    input.disabled=!input.checked&&selected.size>=limit
  }
  $('[data-count]',box).textContent=selected.size+' of '+limit+' selected'
}
function bind(box,key){
  if(key==='website'){
    const url=box.elements.website
    const read=box.elements.readSite
    // While this is on, the pages would be refused after setup, so say it here.
    let offline=''
    if(read)api('privacy').then(privacy=>{
      if(privacy.modelMode!=='on_device_only')return
      offline=privacy.managed?'Your organization set on-device only, so its pages cannot be read. Only the link will be saved.':
        'On-device only is on, so its pages cannot be read yet. Only the link will be saved. To read it later, switch that off under Settings, Models and keys, then use Add knowledge in Brain.'
      check()
    }).catch(()=>{})
    const check=()=>{
      let valid=true
      if(url.value){
        try{
          const link=new URL(url.value)
          valid=!link.username&&!link.password&&!link.hash&&!link.search&&
            (link.protocol==='https:'||link.protocol==='http:'&&['localhost','127.0.0.1'].includes(link.hostname))
        }catch{valid=false}
      }
      url.setCustomValidity(valid?'':'Choose a public HTTPS address without sign-in details or parameters.')
      if(!read)return
      read.disabled=!!offline||!valid||!enabledSite(url.value)
      if(read.disabled)read.checked=false
      $('[role=status]',box).textContent=offline||(read.disabled?'Website reading is disabled for this address. Only the link can be saved.':
        read.checked?'Your agents can use each page after review.':'Only the link will be saved.')
    }
    url.oninput=()=>{if(read)read.checked=false;check()}
    url.onchange=check
    if(read)read.onchange=check
    check()
  }
  if(key==='apps'){
    const search=$('input[type=search]',box)
    search.oninput=()=>{
      const term=search.value.toLowerCase().trim()
      const list=$('.first-apps',box)
      list.scrollTop=0
      for(const option of $$('[data-app]',list))option.hidden=!option.dataset.app.includes(term)
      $('p',list).hidden=!!$('[data-app]:not([hidden])',list)
    }
  }
  if(key==='you'||key==='website'||key==='model')box.oninput=box.onchange=()=>keep(key,box)
  if(key==='agents'&&offered('codingChats'))findCodingChats(box)
  if(key==='you')describe(box)
  if(key==='device')watchAccess(box)
  if(key==='model'&&!s.session.capabilities.onDevice)findModels().then(()=>{
    for(const note of $$('[data-about]',box))note.textContent=about(note.dataset.about)
  }).catch(()=>{})
  if(key==='task')box.elements.task.oninput=e=>{visit.task=e.target.value;remember()}
  if(key==='apps'||key==='agents'){
    const [field,max]=key==='apps'?['apps',12]:['templates',5]
    box.onchange=e=>{
      const x=e.target
      if(x.name==='work'){
        if(x.checked)visit.work.add(x.value)
        else visit.work.delete(x.value)
        show()
        $$('#dialog [name=work]').find(other=>other.value===x.value)?.focus({preventScroll:true})
        return
      }
      if(x.name===field){
        if(x.checked)visit[field].add(x.value)
        else visit[field].delete(x.value)
        updateList(box,field,max)
        remember()
      }
    }
    updateList(box,field,max)
  }
}
// Where the notes are, and whether Hover was already turned on. Setup only reads both, and neither is on a server.
async function describe(box){
  if(onServer())return
  api('health').then(({workspacePath})=>{
    if(workspacePath)$('[data-notes]',box).textContent=workspacePath
  }).catch(()=>{})
  api('privacy').then(privacy=>{
    if(privacy.modelMode!=='on_device_only')return
    const out=$('[data-offline]',box)
    out.textContent='On-device only is on, so agents cannot browse or read websites until you allow it. '+
      (privacy.managed?'Your organization set this, and only your administrator can change it.':
        'A page you open yourself asks you first. You can switch it off after setup, under Settings, Models and keys.')
    out.hidden=false
  }).catch(()=>{})
  const hover=offered('hover')?await api('hover').catch(()=>null):null
  if(hover?.enabled)$('[data-off="Hover"] .first-state',box).textContent='On'
}
let checkAccess
// Reading the state never prompts. It is read again while the step is open, so a tick appears by itself.
function watchAccess(box){
  const read=guard(async()=>{
    if(!box.isConnected){
      clearInterval(timer)
      window.removeEventListener('focus',read)
      return
    }
    await Promise.all(permissions.map(async([key])=>{
      const state=await mac.permission(key)
      const row=$(`[data-permission="${key}"]`,box)
      if(!row)return
      const out=$('.first-state',row), allow=$('button',row)
      const text=words[state]||'Not known'
      if(out.textContent!==text)out.textContent=text
      const granted=state==='granted'
      row.dataset.granted=granted?'1':''
      if(granted&&document.activeElement===allow)$('[type=submit]',box).focus()
      allow.hidden=granted||!words[state]
      const label=state==='denied'?'Open System Settings':'Allow'
      if(allow.textContent!==label){
        allow.textContent=label
        allow.setAttribute('aria-label',label+' for '+$('[data-name]',row).textContent)
      }
    }))
    if(!box.isConnected||!visit)return
    visit.missing=$$('[data-permission]',box).filter(row=>!row.dataset.granted).map(row=>$('[data-name]',row).textContent)
    const summary=visit.missing.length?'Still missing: '+visit.missing.join(', ')+'.':'Everything here is allowed.'
    const out=$('[data-missing]',box)
    if(out.textContent!==summary)out.textContent=summary
  })
  const timer=setInterval(read,1500)
  window.addEventListener('focus',read)
  checkAccess=read
  read()
}
on('setup-allow',async key=>{
  await mac.askPermission(key)
  await checkAccess?.()
})
on('setup-check-models',async(_,el)=>{
  const active=visit
  el.disabled=true
  try{await findModels()}
  finally{el.disabled=false}
  if(visit===active&&el.isConnected){
    show()
    $('[data-cmd=setup-check-models]')?.focus({preventScroll:true})
  }
})
async function saveYou(values){
  const past=s.ws.personal
  const next={name:values.name.trim()||past.name,nickname:values.nickname.trim(),title:values.title.trim()}
  if(Object.entries(next).some(([key,value])=>value!==(past[key]||'')))await preference('personal',next)
}
// The name and the reading start now, so there is something to show on the next card.
async function saveCompany(values){
  const active=visit
  active.website=values.website.trim()
  active.readSite=!!values.readSite
  active.company=values.company.trim()
  const known=facts().find(f=>f.field==='name')?.text||''
  if(active.company&&active.company!==known)await action('company.fact',{field:'name',text:active.company})
  if(!active.readSite||!active.website)return
  await action('company.site',{url:active.website,previous:active.previousSite})
  active.previousSite=active.website
  active.readWith=chosenModel()
  // A site that cannot be noted never holds up setup. The next card says what there is.
  await guard(readCompany)(active.readWith)
}
function chooseModel(model){
  visit.model=model
  if(visit.readWith===null||model===builtIn||model===visit.readWith)return
  visit.readWith=model
  visit.reread=true
  if(!visit.steps.includes('again'))visit.steps.splice(visit.index+1,0,'again')
  // It goes on beside setup. What went wrong is shown with the profile in Brain.
  guard(readCompany)(model)
}
function show(){
  const {index,steps}=visit
  const step=steps[index]
  const [title,view,say]=stages[step]
  remember()
  const count=`${index+1} of ${steps.length}`
  const body=dialog(title,`<header class="line">
    ${face(lead(),28)}<strong>${h(lead().name)}</strong><span class="fill"></span>
    <span class="first-dots" aria-hidden="true">${steps.map((_,i)=>`<i class="${i<=index?'on':''}"></i>`).join('')}</span>
    <small class="sr">${count}</small>${button(visit.repeat?'Close':'Skip setup','setup-skip','','quiet')}</header>
    <p class="first-say">${h(say)}</p>
    ${view()}
    <footer class="line wrap">
      ${index?button(icon('ChevronLeft',15)+' Back','setup-back','','quiet'):''}
      <span class="fill"></span>
      ${step!=='task'?button('Skip for now','setup-skip-step','','quiet'):''}
      <button class="primary" type="submit">${step!=='task'?'Continue':
        visit.templates.size?'Hire '+visit.templates.size+' and finish':'Finish'}</button>
    </footer>`,{cls:'first-run',width:460,close:false,
      submit:async values=>{
        const active=visit
        if(step==='you')await saveYou(values)
        if(step==='website')await saveCompany(values)
        if(step==='learned'||step==='again'){
          await keepShown($('#dialog'))
          await saveTyped()
        }
        if(visit!==active||active.index!==index)return false
        if(step==='model')chooseModel(values.model)
        if(step==='task'){
          visit.task=values.task
          await finish(false)
        }
        else {visit.index++;show()}
        return false
      }})
  bind(body,step)
  announce(`Step ${count}: ${title}`)
  const cancel=guard(()=>finish(true))
  body.parentElement.oncancel=e=>{e.preventDefault();cancel()}
  body.onkeydown=e=>{
    if(e.key!=='Escape')return
    e.preventDefault()
    e.stopPropagation()
    // Escape empties a search. In another field with words in it, it only leaves the field.
    const x=e.target
    if(x.value&&x.matches('input[type=search]')){
      x.value=''
      x.dispatchEvent(new Event('input',{bubbles:true}))
    }else if(x.value&&x.matches('textarea,input:not([type]),input[type=url]'))x.blur()
    else cancel()
  }
  if(!$('[autofocus]',body))($('input:checked',body)||$('input:enabled',body)||$('[type=submit]',body))?.focus({preventScroll:true})
}
async function finish(skip){
  const active=visit
  if(!active||active.saving||active.workspace!==s.ws.id)return
  active.saving=true
  if(active.repeat&&skip){visit=null;return dismiss()}
  const task=skip?'':(active.task??suggested()).trim()
  const data=skip?{}:{model:active.model,mercuryVersion:active.leadVersion,apps:[...active.apps],
    website:active.website,previousSite:active.previousSite,readSite:active.readSite,templates:[...active.templates],zone:zoneNow()}
  const form=$('#dialog.first-run form')
  form.inert=true
  try{
    if(active.repeat)await apply(active)
    else {
      await action('setup.finish',data,{session:true})
      if(s.ws?.id===active.workspace)forget()
    }
    if(s.ws?.id===active.workspace){
      if(form.isConnected)dismiss()
      if(!skip){
        navigate('agents/'+lead().id)
        leaveDraft(task)
      }
    }
  }finally{
    form.inert=false
    active.saving=false
    if(form.isConnected)$('[type=submit]',form)?.focus({preventScroll:true})
  }
}
// The first task waits in Mercury's composer. Only the person can send it.
function leaveDraft(text){
  const thread=mainThread(lead().id)
  const d=thread&&draft(thread.id)
  if(!text||!d)return
  d.text=[d.text.trimEnd(),text].filter(Boolean).join('\n')
  d.nonce=null
  signalDraft(thread.id)
  draw()
}
// Setup finishes only once on the server, so a repeat uses the ordinary actions. It only adds or
// changes what was chosen; agents, chats, files and the website stay unless a new value was entered.
async function apply(choice){
  const moved=()=>s.ws?.id!==choice.workspace
  const mercury=lead()
  if(choice.model&&choice.model!==mercury.model){
    await action('agent.change',{id:mercury.id,version:choice.leadVersion,changes:{model:choice.model}})
  }
  if(moved())return
  const apps=[...choice.apps], before=s.ws.member.apps||[]
  if(apps.length!==before.length||apps.some(name=>!before.includes(name))){
    await action('settings',{group:'member',values:{apps},previous:{}})
  }
  if(choice.website&&choice.website!==choice.previousSite){
    await action('settings',{group:'workspace',values:{website:choice.website},previous:{website:choice.previousSite}})
    choice.previousSite=choice.website
  }
  for(const template of choice.templates){
    if(moved())return
    const agent=await action('catalog.hire',{template})
    if(choice.model&&agent.model!==choice.model){
      await action('agent.change',{id:agent.id,version:agent.version,changes:{model:choice.model}})
    }
    choice.templates.delete(template)
  }
  if(visit===choice)visit=null
}
on('setup-skip',()=>finish(true))
on('setup-back',()=>{
  if(!visit?.index||visit.saving)return
  visit.index--
  if(visit.steps[visit.index]==='model')visit.leadVersion=lead().version
  if(visit.steps[visit.index]==='website')visit.previousSite=s.ws.workspace.website
  show()
})
on('setup-skip-step',()=>{
  const step=visit.steps[visit.index]
  if(step==='website'){visit.website='';visit.readSite=false;visit.company=null}
  if(step==='model')visit.model=''
  if(step==='apps')visit.apps.clear()
  if(step==='agents'){visit.templates.clear();visit.work.clear()}
  visit.index++
  show()
})

export function firstCard(){
  const plan=all('welcome')[0]
  if(!plan)return ''
  let title,caption,control
  if(plan.site){
    const site=get(plan.site)
    const pages=all('source').filter(a=>a.site===plan.site)
    const pending=all('knowledge').filter(k=>k.state==='pending'&&pages.some(p=>p.id===k.source))
    title=site?'Your website':'Website disconnected'
    caption=site?`${site.title} · ${site.status} · ${pages.length} saved · ${pending.length} to review`:'Check Sources for any pages you kept.'
    control=button('View sources','go',site?'brain/website/'+plan.site:'brain/sources','btn')
  }else if(plan.agents.length){
    const agent=get(plan.agents[0])
    title=agent&&!agent.archived?agent.name:'Agent unavailable'
    caption=agent?.purpose||'This agent is no longer in your roster.'
    control=agent&&!agent.archived?button('Open chat','agent',agent.id,'btn'):''
  }else{
    const name=plan.apps[0]
    title=name
    caption='You chose this app during setup. Your agents cannot use it until you connect it and allow them.'
    control=button('View app','app-detail',name,'btn')
  }
  return `<section aria-label="From setup" class="request setup-card welcome-card">
    <h3>${h(title)}</h3><p class="dialog-hint">${h(caption)}</p>
    <div class="flex end">${button(plan.apps.length+plan.agents.length+Number(!!plan.site)>1?'Next':'Done','welcome-next',plan.id+'|'+plan.version,'quiet')}${control}</div></section>`
}
on('welcome-next',key=>{
  const [id,v]=key.split('|')
  return action('setup.next',{id,version:Number(v)})
})
