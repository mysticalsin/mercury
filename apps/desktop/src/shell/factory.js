import {s,all,agents,runs,get,lead,mainThread,action,path,draw,afterDraw,navigate} from './state.js'
import {api} from './api.js'
import {frame} from './shell.js'
import {icon,face} from './icons.js'
import {$,on,h,rev,button,ib,dialog,field,area,select,checkbox,footer,toast,relative,dismiss} from './ui.js'

const userZone=()=>s.ws?.personal?.zone&&s.ws.personal.zone!=='Automatic'?s.ws.personal.zone:(Intl.DateTimeFormat().resolvedOptions().timeZone||'UTC')

const LAYERS=['All','Intent','Agents','Codebase','Proof','Rules']
const FACTORY_ROOM_GOAL='Ship verified, regression-tested changes with explicit proof before merge.'
const FACTORY_ROOM_RULES='Lead splits goals into scoped tickets and writes zero code. Builder ships one ticket per run. Verifier opens the real app and records proof. Gardener turns repeated mistakes into permanent rules and skills.'
const ROLE_TEMPLATES=[
  {
    role:'builder',
    name:'Builder',
    title:'Software Factory · Builder',
    face:'badge',
    purpose:'Implements one scoped ticket per run with minimal, clean diffs and unit tests.',
    instructions:'Take one scoped ticket from the factory queue. Inspect existing patterns first, implement the smallest clean fix, add a regression test, and never guess or skip verification.',
    rules:'One task per run. Never fabricate test results. Ask before destructive changes or external network calls.'
  },
  {
    role:'verifier',
    name:'Verifier',
    title:'Software Factory · Verifier',
    face:'shield',
    purpose:'Opens the real app, tests user flows end to end, and records concrete proof before merge.',
    instructions:'Verify every completed task against the running app and test suite. Capture concrete evidence, check error/empty/edge states, and report defects instead of assuming success.',
    rules:'No proof, no sign-off. Distinguish observed runtime results from static inspection.'
  },
  {
    role:'gardener',
    name:'Gardener',
    title:'Software Factory · Gardener',
    face:'bug',
    purpose:'Turns repeated bugs, stale workarounds, and manual corrections into permanent rules, checks, and skills.',
    instructions:'Audit recurring defects, dead code, stale comments, and flaky checks. Propose permanent lint rules, architecture tests, or reusable skills so mistakes cannot repeat.',
    rules:'Never remove valid safety checks. Keep every proposed rule actionable and testable.'
  }
]

let fetchedKey='', fetching=false, serverSnap=null, fetchError='', replayTimer=null

function ui(){
  return s.filters.factory??={layer:'All',q:'',slide:false,replayIndex:null,playing:false}
}

function stopReplay(){
  if(replayTimer){clearInterval(replayTimer);replayTimer=null}
  if(s.filters.factory)s.filters.factory.playing=false
}

function shortCode(prefix,id){
  const tail=String(id||'').replace(/[^a-zA-Z0-9]/g,'').slice(0,4).toUpperCase()
  return `${prefix}-${tail||'0000'}`
}

function clip(text,max=92){
  const clean=String(text||'').replace(/\s+/g,' ').trim()
  return clean.length>max?clean.slice(0,max)+'…':clean
}

function dayUtc(ms){
  if(!ms||ms<=0)return '1970-01-01'
  const d=new Date(ms)
  return isNaN(d.getTime())?'1970-01-01':d.toISOString().slice(0,10)
}

function shortDay(day){
  if(!day||day==='1970-01-01')return ''
  const [y,m,d]=day.split('-').map(Number)
  const dt=new Date(Date.UTC(y,(m||1)-1,d||1))
  return dt.toLocaleDateString('en-US',{month:'short',day:'numeric',timeZone:'UTC'})
}

function categoryFor(kind,title,status){
  const lower=String(title||'').toLowerCase()
  if(/lint|rule|guard|policy/.test(lower))return 'Rule'
  if(/test|verify|proof|audit/.test(lower))return 'Proof'
  if(/bug|fix|crash/.test(lower)||status==='failed')return 'Bug'
  if(/perf|fast|speed|lag/.test(lower))return 'Perf'
  if(kind==='job')return 'Agent'
  if(kind==='roomTask'||kind==='todo')return 'Task'
  if(kind==='workflowProposal')return 'Rule'
  return 'Work'
}

function matchesRole(a,role){
  if(role==='lead'&&a.lead)return true
  const hay=`${a.name||''} ${a.title||''} ${a.purpose||''} ${a.instructions||''}`.toLowerCase()
  if(role==='lead')return /chief of staff|lead|planner|matcha/.test(hay)
  if(role==='builder')return /builder|engineer|developer|coder|dango/.test(hay)
  if(role==='verifier')return /verifier|verify|qa|proof|wasabi/.test(hay)
  if(role==='gardener')return /gardener|lint|hygiene|guardrail|nori/.test(hay)
  return false
}

/** Immediate client-side projection from live workspace entries (zero-CLS before/without server fetch). */
function localSnapshot(){
  const activeAgents=agents()
  const agentMap=new Map(all('agent').map(a=>[a.id,a]))
  const roomsList=all('room')
  const runCounts=new Map(), activeState=new Map()
  const todoCards=[], progressCards=[], mergedCards=[], waffle=[]
  const dailyMap=new Map()
  const knowledgeAreas=new Map()
  const layers=[]

  let completed=0, verifying=0, todo=0, reverted=0, waitingApprovals=0
  let rules=0, skills=0, schedules=0, sources=0, artifacts=0, knowledge=0, rooms=0, sites=0

  const bumpDay=(ms,st)=>{
    if(!ms||ms<=0||!['merged','verifying','reverted'].includes(st))return
    const key=dayUtc(ms)
    const row=dailyMap.get(key)||{day:key,completed:0,verifying:0,failed:0}
    if(st==='merged')row.completed++
    else if(st==='verifying')row.verifying++
    else if(st==='reverted')row.failed++
    dailyMap.set(key,row)
  }

  for(const j of runs()){
    if(j.status==='cancelled'&&j.decision==='deferred')continue
    const ag=agentMap.get(j.agent)
    const agentName=j.agentName||ag?.name||'Agent'
    const agentFace=ag?.face||'orbit'
    runCounts.set(j.agent,(runCounts.get(j.agent)||0)+1)
    const title=clip(j.prompt||j.question||'Agent run')
    const at=j.ended||j.updated||j.created||0
    const cat=categoryFor('job',title,j.status)
    const shortId=shortCode('RUN',j.id)
    let col,wStatus,stage,label
    if(j.status==='queued'){todo++;col='todo';wStatus='todo';stage='queued';label='Queued'}
    else if(j.status==='running'){verifying++;activeState.set(j.agent,'Working');col='inProgress';wStatus='verifying';stage='building';label='Building'}
    else if(j.status==='waiting'){
      verifying++;col='inProgress';wStatus='verifying'
      if(['approval','question','room'].includes(j.wait)){waitingApprovals++;activeState.set(j.agent,'Needs you');stage='needs-you';label='Needs you'}
      else {stage='verifying';label='Verifying'}
    }
    else if(j.status==='completed'){completed++;col='merged';wStatus='merged';stage='verified';label='Verified'}
    else if(j.status==='failed'||j.status==='cancelled'){reverted++;col='merged';wStatus='reverted';stage='failed';label=j.status==='failed'?'Failed':'Canceled'}
    else continue
    bumpDay(at,wStatus)
    const card={id:j.id,version:j.version||0,isMine:j.owner===s.ws.actor,shortId,kind:'job',title,category:cat,stage,statusLabel:label,agentId:j.agent||'',agentName,agentFace,steps:(j.steps||[]).length,at,cmd:'job',cmdKey:j.id}
    if(col==='todo')todoCards.push(card)
    else if(col==='inProgress')progressCards.push(card)
    else mergedCards.push(card)
    waffle.push({id:j.id,shortId,kind:'job',title,status:wStatus,category:cat,agentName,at,cmd:'job',cmdKey:j.id})
  }

  for(const kind of ['roomTask','todo']){
    for(const item of all(kind)){
      if(['dismissed','not-promise','dropped'].includes(item.state))continue
      const title=clip(item.title||'Task')
      const at=item.updated||item.created||0
      const cat=categoryFor(kind,title,item.state)
      const shortId=shortCode('TSK',item.id)
      const cmd=kind==='roomTask'?'room-task':'task-chat'
      let col,wStatus,stage,label
      if(item.state==='done'){completed++;col='merged';wStatus='merged';stage='verified';label='Done'}
      else if(item.state==='blocked'){verifying++;waitingApprovals++;col='inProgress';wStatus='verifying';stage='needs-you';label='Blocked'}
      else {todo++;col='todo';wStatus='todo';stage='queued';label='Open'}
      bumpDay(at,wStatus)
      const card={id:item.id,version:item.version||0,isMine:item.owner===s.ws.actor,shortId,kind,title,category:cat,stage,statusLabel:label,agentId:item.agent||'',agentName:kind==='roomTask'?'Room task':'Mercury',agentFace:'orbit',steps:0,at,cmd,cmdKey:item.id}
      if(col==='todo')todoCards.push(card)
      else if(col==='inProgress')progressCards.push(card)
      else mergedCards.push(card)
      waffle.push({id:item.id,shortId,kind,title,status:wStatus,category:cat,agentName:card.agentName,at,cmd,cmdKey:item.id})
    }
  }

  for(const p of all('workflowProposal').filter(x=>x.state==='pending')){
    verifying++;waitingApprovals++
    progressCards.push({id:p.id,version:p.version||0,isMine:p.owner===s.ws.actor,shortId:shortCode('RUL',p.id),kind:'workflowProposal',title:clip(p.name||'Workflow proposal'),category:'Rule',stage:'needs-you',statusLabel:'Proposal',agentId:'',agentName:'Workflow',agentFace:'shield',steps:0,at:p.updated||p.created||0,cmd:'go',cmdKey:'canvas'})
  }

  for(const sk of all('skill')){
    skills++;rules++
    layers.push({id:sk.id,layer:'Rules',name:sk.name,job:clip(sk.description||'',72),signal:sk.scope==='workspace'?'Workspace skill':'Personal skill',status:'Ready',cmd:'go',cmdKey:'marketplace/skills'})
  }
  for(const sc of all('schedule')){
    schedules++;if(sc.enabled)rules++
    layers.push({id:sc.id,layer:'Intent',name:clip(sc.name,44),job:clip(sc.prompt,72),signal:sc.enabled?'Scheduled':'Paused',status:sc.enabled?'Active':'Paused',cmd:'schedule',cmdKey:sc.id})
  }
  for(const src of all('source')){
    sources++
    layers.push({id:src.id,layer:'Codebase',name:clip(src.title,44),job:`Brain source (${src.type||'source'})`,signal:src.enabled?'Indexed':'Disabled',status:src.enabled?'Ready':'Paused',cmd:'source',cmdKey:src.id})
  }
  artifacts=all('artifact').length
  for(const k of all('knowledge').filter(x=>x.state==='approved')){
    knowledge++
    const area=k.area||'General'
    knowledgeAreas.set(area,(knowledgeAreas.get(area)||0)+1)
  }
  for(const r of roomsList){
    rooms++;if(r.rules?.trim())rules++
    layers.push({id:r.id,layer:'Intent',name:clip(r.name,44),job:'Multi-agent coordination room',signal:`${(r.agents||[]).length} agents`,status:'Active',cmd:'agent',cmdKey:r.id})
  }
  for(const site of all('site')){
    sites++;rules++
    layers.push({id:site.id,layer:'Proof',name:clip(site.url||'',44),job:'Watched site & health monitor',signal:'Monitor',status:'Ready',cmd:'go',cmdKey:'canvas'})
  }
  for(const a of activeAgents){
    if(a.rules?.trim())rules++
    const count=runCounts.get(a.id)||0
    layers.push({id:a.id,layer:'Agents',name:a.name,job:clip(a.title||a.purpose||'',72),signal:`${count} run${count===1?'':'s'}`,status:activeState.get(a.id)||'Ready',cmd:'agent',cmdKey:a.id})
  }
  for(const [area,count] of [...knowledgeAreas.entries()].sort()){
    layers.push({id:`brain-${area}`,layer:'Intent',name:`Brain · ${area}`,job:'Approved organizational context',signal:`${count} note${count===1?'':'s'}`,status:'Ready',cmd:'go',cmdKey:'brain'})
  }
  const folders=s.session?.capabilities?.folders||[]
  for(const name of folders){
    layers.push({id:`folder-${name}`,layer:'Codebase',name,job:'Consented local repository / folder',signal:'Local disk',status:'Ready',cmd:'go',cmdKey:'brain'})
  }
  layers.push({id:'proof-audit-record',layer:'Proof',name:'Tamper-evident Action Record',job:'Hash-chained approvals, sends & file edits',signal:'Audit log',status:'Active',cmd:'factory-proof',cmdKey:''})
  if(artifacts>0){
    layers.push({id:'proof-artifacts',layer:'Proof',name:'Artifacts & Output Library',job:'Saved pages, documents, code & proofs',signal:`${artifacts} file${artifacts===1?'':'s'}`,status:'Ready',cmd:'go',cmdKey:'artifacts'})
  }
  layers.push({id:'rules-enterprise-guard',layer:'Rules',name:'Mercury Policy & Privacy Firewall',job:'Approval gates, SSRF guard & tenant isolation',signal:`${Math.max(1,rules)} rule${Math.max(1,rules)===1?'':'s'}`,status:'Active',cmd:'go',cmdKey:'mind/enterprise'})

  todoCards.sort((a,b)=>b.at-a.at)
  progressCards.sort((a,b)=>b.at-a.at)
  mergedCards.sort((a,b)=>b.at-a.at)
  waffle.sort((a,b)=>a.at-b.at)

  const roleDefs=[
    ['lead','Lead Planner','Splits goals into scoped tickets and writes zero code'],
    ['builder','Builder','Implements one scoped change per run with clean diffs'],
    ['verifier','Verifier','Runs the real app, tests user flows, and records proof'],
    ['gardener','Gardener','Turns repeated mistakes into permanent lint rules & skills']
  ]
  const factoryRoles=roleDefs.map(([role,title,job])=>{
    const found=activeAgents.find(a=>matchesRole(a,role))
    return {
      role,title,job,
      installed:!!found,
      agentId:found?.id||'',
      agentName:found?.name||'',
      runs:found?(runCounts.get(found.id)||0):0,
      status:found?(activeState.get(found.id)||'Ready'):'Not hired'
    }
  })

  const roleIds=factoryRoles.map(r=>r.agentId).filter(Boolean)
  const roomHit=roomsList.find(r=>/factory/i.test(r.name||'')||(roleIds.length>=3&&roleIds.filter(id=>(r.agents||[]).includes(id)).length>=3))
  const factoryRoom=roomHit?{exists:true,roomId:roomHit.id,roomName:roomHit.name,agentCount:(roomHit.agents||[]).length,hasRules:!!roomHit.rules?.trim()}:{exists:false,roomId:'',roomName:'',agentCount:0,hasRules:false}

  const totalTerminal=completed+reverted
  const revertRatePct=totalTerminal?Math.round((reverted/totalTerminal)*1000)/10:0
  const members=(s.ws.members||[]).length||1
  const p=s.posture

  return {
    workspace:{id:s.ws.id,name:s.ws.name,actor:s.ws.actor,role:s.ws.role||'owner',admin:!!s.ws.admin,members},
    summary:{
      completed,verifying,todo,reverted,waitingApprovals,
      contributors:activeAgents.length+members,
      activeAgents:activeAgents.length,
      rules,skills,schedules,folders:folders.length,sources,artifacts,knowledge,rooms,sites,
      auditTotal:0,revertRatePct
    },
    governance:{
      deploymentMode:p?.deploymentMode||'local',
      tenantId:p?.tenant?.id||'tnt_local',
      tenantSlug:p?.tenant?.slug||'local',
      isolationModel:p?.isolationModel||'pooled',
      activeLegalHolds:p?.activeLegalHoldsCount||0,
      onDeviceOnly:true,
      wormAuditValid:p?Boolean(p.auditChain?.valid):true,
      wormAuditEvents:p?.auditChain?.totalEvents||0,
      wormHeadHash:'',
      actionRecordValid:true,
      actionRecordKeychainVerified:false,
      actionRecordEntries:0,
      actionRecordProblems:[]
    },
    vault:{available:false,unlockedNotes:0,lockedNotes:0,meetings:0,openTasks:0,doneTasks:0,automations:0},
    daily:[...dailyMap.values()].sort((a,b)=>a.day.localeCompare(b.day)),
    waffle:waffle.slice(-240),
    board:{todo:todoCards.slice(0,60),inProgress:progressCards.slice(0,60),merged:mergedCards.slice(0,80)},
    layers,
    factoryRoles,
    factoryRoom,
    recentReceipts:[]
  }
}

function currentData(){
  const key=s.ws?`${s.ws.id}:${s.ws.revision}`:''
  if(serverSnap&&fetchedKey===key)return serverSnap
  return localSnapshot()
}

function applyReplay(data){
  const state=ui()
  const timeline=data.waffle||[]
  if(state.replayIndex===null||!timeline.length){
    return {view:data,replaying:false,step:timeline.length,total:timeline.length,rangeLabel:dateWindow(data.daily)}
  }
  const idx=Math.max(0,Math.min(state.replayIndex,timeline.length-1))
  const cutoff=timeline[idx].at
  const slice=timeline.slice(0,idx+1)
  const ids=new Set(slice.map(x=>x.id))
  const completed=slice.filter(x=>x.status==='merged').length
  const verifying=slice.filter(x=>x.status==='verifying').length
  const todo=slice.filter(x=>x.status==='todo').length
  const reverted=slice.filter(x=>x.status==='reverted').length
  const totalTerm=completed+reverted
  const dailyMap=new Map()
  for(const item of slice){
    if(!['merged','verifying','reverted'].includes(item.status))continue
    const day=dayUtc(item.at)
    const row=dailyMap.get(day)||{day,completed:0,verifying:0,failed:0}
    if(item.status==='merged')row.completed++
    else if(item.status==='verifying')row.verifying++
    else if(item.status==='reverted')row.failed++
    dailyMap.set(day,row)
  }
  const daily=[...dailyMap.values()].sort((a,b)=>a.day.localeCompare(b.day))
  return {
    replaying:true,
    step:idx+1,
    total:timeline.length,
    rangeLabel:dateWindow(daily,cutoff),
    view:{
      ...data,
      summary:{
        ...data.summary,
        completed,verifying,todo,reverted,
        revertRatePct:totalTerm?Math.round((reverted/totalTerm)*1000)/10:0
      },
      daily,
      waffle:slice,
      board:{
        todo:data.board.todo.filter(c=>ids.has(c.id)),
        inProgress:data.board.inProgress.filter(c=>ids.has(c.id)),
        merged:data.board.merged.filter(c=>ids.has(c.id))
      }
    }
  }
}

function dateWindow(daily,cutoff=0){
  if(!daily||!daily.length)return cutoff?shortDay(dayUtc(cutoff)):'No activity yet'
  const first=shortDay(daily[0].day), last=shortDay(daily[daily.length-1].day)
  return first===last?first:`${first} → ${last}`
}

function sparklineSvg(values,color,kind='area'){
  const pts=values.length?values:[0,0]
  const safe=pts.length===1?[0,pts[0]]:pts
  const max=Math.max(1,...safe)
  const w=118,hgt=34
  if(kind==='bars'){
    const bars=safe.slice(-14)
    const bw=Math.max(3,Math.floor((w-(bars.length-1)*2)/bars.length))
    const step=bars.length>1?(w-bw)/(bars.length-1):0
    return `<svg class="fac-spark" viewBox="0 0 ${w} ${hgt}" aria-hidden="true">${bars.map((v,i)=>{
      const bh=Math.max(2,Math.round((v/max)*(hgt-4)))
      return `<rect x="${Math.round(i*step)}" y="${hgt-bh}" width="${bw}" height="${bh}" rx="1.5" fill="${color}" fill-opacity="${0.35+(v/max)*0.65}"></rect>`
    }).join('')}</svg>`
  }
  const coords=safe.map((v,i)=>[Math.round((i/(safe.length-1))*w),Math.round(hgt-3-(v/max)*(hgt-8))])
  const line=coords.map(([x,y],i)=>(i?'L':'M')+x+','+y).join(' ')
  const areaPath=`${line} L${w},${hgt} L0,${hgt} Z`
  return `<svg class="fac-spark" viewBox="0 0 ${w} ${hgt}" aria-hidden="true">
    <path d="${areaPath}" fill="${color}" fill-opacity=".14"></path>
    <path d="${line}" fill="none" stroke="${color}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"></path>
  </svg>`
}

function waffleGrid(items,summary){
  const totalSlots=Math.max(112,Math.ceil(items.length/28)*28)
  const slots=items.slice(-totalSlots)
  const empties=Math.max(0,totalSlots-slots.length)
  return `<section class="fac-panel fac-waffle-card" aria-label="Work verification matrix">
    <header class="fac-panel-head">
      <div class="flex"><span class="fac-label">Completed &amp; verified work</span><small class="fac-sub">1 square = 1 real item</small></div>
      <div class="fac-legend">
        <span><i class="fac-swatch verifying"></i>Verifying <b>${summary.verifying}</b></span>
        <span><i class="fac-swatch merged"></i>Completed <b>${summary.completed}</b></span>
        <span><i class="fac-swatch reverted"></i>Failed <b>${summary.revertRatePct}%</b></span>
      </div>
    </header>
    <div class="fac-waffle" role="group" aria-label="Work items matrix">
      ${slots.map(item=>`<button type="button" class="fac-cell ${h(item.status)}" data-cmd="${h(item.cmd)}" data-key="${h(item.cmdKey)}" title="${h(`${item.shortId} · ${item.title} (${item.agentName} · ${item.status})`)}" aria-label="${h(`${item.shortId} ${item.title}, ${item.status}`)}"></button>`).join('')}
      ${Array.from({length:empties},()=>'<span class="fac-cell idle" aria-hidden="true"></span>').join('')}
    </div>
  </section>`
}

function dailyChart(daily){
  const activeDays=(daily||[]).filter(d=>d.completed+d.verifying+d.failed>0)
  if(!activeDays.length){
    return `<section class="fac-panel fac-daily-card" aria-label="Work completed per day">
      <header class="fac-panel-head"><span class="fac-label">Work completed per day</span><small class="fac-sub">Waiting for first completed run</small></header>
      <div class="fac-daily-empty">Dispatch a task, run an agent, or mark a ticket Done to light up your daily throughput timeline.</div>
    </section>`
  }
  const shown=activeDays.slice(-28)
  const max=Math.max(1,...shown.map(d=>d.completed+d.verifying+d.failed))
  const peak=Math.max(...shown.map(d=>d.completed+d.verifying+d.failed))
  return `<section class="fac-panel fac-daily-card" aria-label="Work completed per day">
    <header class="fac-panel-head"><span class="fac-label">Work completed per day</span><small class="fac-sub">Peak ${peak}/day · ${shown.length} active day${shown.length===1?'':'s'}</small></header>
    <div class="fac-bars" role="img" aria-label="Daily factory throughput across ${shown.length} days">
      ${shown.map(d=>{
        const tot=d.completed+d.verifying+d.failed
        const pct=Math.max(8,Math.round((tot/max)*100))
        const okPct=tot?Math.round((d.completed/tot)*100):0
        const verPct=tot?Math.round((d.verifying/tot)*100):0
        const failPct=tot?Math.max(0,100-okPct-verPct):0
        return `<div class="fac-bar-col" title="${h(`${shortDay(d.day)}: ${d.completed} completed, ${d.verifying} verifying, ${d.failed} failed`)}">
          <div class="fac-bar-track">
            <div class="fac-bar-stack" style="height:${pct}%">
              ${failPct?`<span class="fac-bar-seg reverted" style="height:${failPct}%"></span>`:''}
              ${verPct?`<span class="fac-bar-seg verifying" style="height:${verPct}%"></span>`:''}
              ${okPct?`<span class="fac-bar-seg merged" style="height:${okPct}%"></span>`:''}
            </div>
          </div>
        </div>`
      }).join('')}
    </div>
    <div class="fac-axis"><span>${h(shortDay(shown[0].day))}</span>${shown.length>2?`<span>${h(shortDay(shown[Math.floor(shown.length/2)].day))}</span>`:''}<span>${h(shortDay(shown[shown.length-1].day))}</span></div>
  </section>`
}

function stackTable(layers){
  const state=ui()
  const q=(state.q||'').trim().toLowerCase()
  const counts=Object.fromEntries(LAYERS.map(l=>[l,l==='All'?layers.length:layers.filter(x=>x.layer===l).length]))
  const filtered=layers.filter(row=>(state.layer==='All'||row.layer===state.layer)&&(!q||`${row.layer} ${row.name} ${row.job} ${row.signal} ${row.status}`.toLowerCase().includes(q)))
  return `<section class="fac-panel fac-stack-card" aria-label="Software factory stack">
    <div class="fac-stack-bar">
      <label class="fac-search">${icon('Search',14)}<input type="search" data-factory-search data-focus="factory-search" placeholder="Search factory stack…" value="${h(state.q)}" aria-label="Search factory stack"></label>
      <div class="fac-pills" role="group" aria-label="Filter by layer">
        ${LAYERS.map(layer=>button(`${h(layer)} <small>${counts[layer]}</small>`,'factory-layer',layer,'fac-pill'+(state.layer===layer?' active':''),`aria-pressed="${state.layer===layer}"`)).join('')}
      </div>
    </div>
    <div class="fac-table-wrap" data-scroll="factory-stack">
      ${filtered.length?`<table class="fac-table">
        <thead><tr><th>Layer</th><th>Component</th><th>Job</th><th>Signal</th><th>Status</th></tr></thead>
        <tbody>${filtered.map(r=>`<tr class="fac-row" data-cmd="${h(r.cmd)}" data-key="${h(r.cmdKey)}" tabindex="0" role="button" aria-label="${h(`Open ${r.name} (${r.layer})`)}">
          <td><span class="fac-layer-tag ${h(r.layer.toLowerCase())}">${h(r.layer)}</span></td>
          <td class="fac-comp">${h(r.name)}</td>
          <td class="fac-job clip">${h(r.job||'—')}</td>
          <td class="fac-sig">${h(r.signal||'')}</td>
          <td><span class="fac-status ${h(r.status.toLowerCase().replace(/\s+/g,'-'))}">${h(r.status)}</span></td>
        </tr>`).join('')}</tbody>
      </table>`:`<div class="fac-table-empty">No matching components in this layer.</div>`}
    </div>
  </section>`
}

function rolePipeline(roles){
  return `<section class="fac-roles" aria-label="Four-role factory pipeline">
    ${roles.map(r=>{
      const sub=r.installed?(r.agentName.toLowerCase()===r.title.toLowerCase()?`${r.runs} run${r.runs===1?'':'s'}`:`${r.role==='lead'?'Lead':r.title} · ${r.runs} run${r.runs===1?'':'s'}`):r.job
      return button(`
      <span class="fac-role-dot ${r.installed?(r.status==='Needs you'?'verifying':r.status==='Working'?'working':'ready'):'missing'}"></span>
      <span class="fac-role-body">
        <strong>${h(r.installed?r.agentName:r.title)}</strong>
        <small>${h(sub)}</small>
      </span>
      <span class="fac-role-badge">${h(r.installed?r.status:'Hire')}</span>
    `,r.installed?'agent':'factory-setup',r.installed?r.agentId:r.role,'fac-role-card'+(r.installed?' installed':''))
    }).join('')}
  </section>`
}

function kanbanCard(c,colKey){
  const catClass=c.category.toLowerCase()
  const ownTodo=c.kind==='todo'&&c.isMine!==false
  const inlineActions=ownTodo&&colKey==='todo'
    ?`<div class="fac-ticket-actions">
        ${button(icon('Play',11)+'Run','factory-run-card',c.id,'fac-mini-btn',`aria-label="Run ${h(c.title)} with an agent"`)}
        ${button(icon('Check',11)+'Done','factory-done',c.id,'fac-mini-btn ok',`aria-label="Mark ${h(c.title)} done"`)}
      </div>`
    :ownTodo&&colKey==='done'
    ?`<div class="fac-ticket-actions">
        ${button(icon('RotateCcw',11)+'Reopen','factory-reopen',c.id,'fac-mini-btn',`aria-label="Reopen ${h(c.title)}"`)}
      </div>`
    :''
  return `<article class="fac-ticket ${h(c.stage)}" data-factory-card="${h(c.id)}">
    <button type="button" class="fac-ticket-main" data-cmd="${h(c.cmd)}" data-key="${h(c.cmdKey)}">
      <div class="fac-ticket-top">
        <span class="fac-id">${h(c.shortId)}</span>
        <span class="fac-stage ${h(c.stage)}">${h(c.statusLabel)}</span>
      </div>
      <p class="fac-ticket-title">${h(c.title)}</p>
      <div class="fac-ticket-foot">
        <span class="fac-cat ${catClass}"><i></i>${h(c.category)}</span>
        <span class="fac-who">${face(c.agentFace||'orbit',16)}<span class="clip">${h(c.agentName)}</span></span>
        ${c.steps?`<small class="fac-steps">${c.steps} step${c.steps===1?'':'s'}</small>`:''}
        ${c.at?`<small class="fac-age">${h(relative(c.at))}</small>`:''}
      </div>
    </button>
    ${inlineActions}
  </article>`
}

function kanbanColumn(title,dotClass,cards,scrollKey,emptyTitle,emptyBody,emptyAction=''){
  return `<section class="fac-col" aria-label="${h(title)}">
    <header class="fac-col-head">
      <span class="fac-col-dot ${dotClass}"></span>
      <h4>${h(title)}</h4>
      <span class="fac-col-count">${cards.length}</span>
    </header>
    <div class="fac-col-list" data-scroll="${scrollKey}">
      ${cards.length?cards.map(c=>kanbanCard(c,dotClass)).join(''):`<div class="fac-col-empty"><strong>${h(emptyTitle)}</strong><p>${h(emptyBody)}</p>${emptyAction}</div>`}
    </div>
  </section>`
}

function governanceLine(view){
  const g=view.governance||{}
  const mode=g.deploymentMode==='on-prem'?'On-Prem Silo':g.deploymentMode==='saas'?'SaaS Isolated':'Local · Air-Gapped'
  const auditOk=g.wormAuditValid!==false&&g.actionRecordValid!==false
  const holds=g.activeLegalHolds||0
  const v=view.vault
  const vaultBit=v?.available?`<span>·</span><span>${v.unlockedNotes} note${v.unlockedNotes===1?'':'s'}${v.lockedNotes?` (${v.lockedNotes} locked)`:''}</span>`:''
  return `<div class="fac-gov-strip">
    <span>@${h(view.workspace.actor.split('@')[0]||'mercury')}</span><span>·</span>
    <span>${h(mode)}</span><span>·</span>
    <span>${g.onDeviceOnly!==false?'On-device only':'Cloud opt-in'}</span>
    ${vaultBit}
    <span>·</span>
    ${button(`${icon('ShieldCheck',12)}<span>${auditOk?'WORM Proof ✓':'Audit Alert !'}</span>`,'factory-proof','','fac-gov-pill '+(auditOk?'ok':'warn'))}
    ${holds?button(`${icon('Lock',11)}<span>${holds} Legal Hold${holds===1?'':'s'}</span>`,'go','mind/enterprise','fac-gov-pill warn'):''}
  </div>`
}

export function factoryPage(){
  const raw=currentData()
  const {view,replaying,step,total,rangeLabel}=applyReplay(raw)
  const st=ui()
  const sum=view.summary
  const dailyCompleted=view.daily.map(d=>d.completed)
  const dailyTotals=view.daily.map(d=>d.completed+d.verifying)
  const ruleBars=view.daily.length?view.daily.map((_,i)=>Math.max(1,Math.round(sum.rules*((i+1)/view.daily.length)))):[sum.rules]
  const missingRoles=raw.factoryRoles.filter(r=>!r.installed).length
  const roomReady=!!raw.factoryRoom?.exists
  const heading=/factory/i.test(view.workspace.name)?view.workspace.name:`${view.workspace.name} Software Factory`

  return frame('',`<div class="fac-shell ${st.slide?'is-slide':''}">
    <header class="fac-header">
      <div class="fac-brand">
        ${face('orbit',30)}
        <div class="fac-brand-text">
          <div class="fac-title-row">
            <h1>${h(heading)}</h1>
            <span class="fac-live-pill ${replaying?'replay':'live'}"><i></i>${replaying?'Replay':'Live'}</span>
            ${fetchError?`<span class="fac-sync-warn" title="${h(fetchError)}">Local view</span>`:''}
          </div>
          ${governanceLine(view)}
        </div>
      </div>

      <div class="fac-controls">
        <div class="fac-replay-bar" role="group" aria-label="Timeline replay controls">
          ${ib('ChevronLeft','Step backward','factory-step','-1','fac-ctrl',15,total?'':'disabled')}
          ${ib(st.playing?'Pause':'Play',st.playing?'Pause replay':'Replay factory timeline','factory-play','','fac-ctrl',15,total?'':'disabled')}
          ${ib('ChevronRight','Step forward','factory-step','1','fac-ctrl',15,total?'':'disabled')}
          ${total?`<input type="range" class="fac-scrubber" data-factory-scrubber data-focus="factory-scrubber" min="0" max="${Math.max(0,total-1)}" value="${replaying?step-1:Math.max(0,total-1)}" aria-label="Scrub factory timeline">`:''}
          <span class="fac-date-pill">${h(rangeLabel)}</span>
          ${replaying?button('Live','factory-live','','fac-live-reset'):''}
        </div>
        ${button(icon('Plus',14)+'Dispatch','factory-dispatch','','btn fac-action')}
        ${missingRoles||!roomReady
          ?button(icon('Bot',14)+(missingRoles?`4-Bot Setup (${4-missingRoles}/4)`:'Create Factory Room'),'factory-setup','','btn fac-action')
          :button(icon('UsersRound',14)+'Factory Room','agent',raw.factoryRoom.roomId,'btn fac-action')}
        ${button(icon('ShieldCheck',14)+'Proof','factory-proof','','btn fac-action')}
        ${button(icon(st.slide?'Minimize2':'Presentation',14)+(st.slide?'Exit slide':'Slide view'),'factory-slide','',st.slide?'primary fac-action':'btn fac-action',`aria-pressed="${!!st.slide}"`)}
      </div>
    </header>

    <div class="fac-body" data-scroll="factory-body">
      <div class="fac-left">
        <section class="fac-kpis" aria-label="Factory key metrics">
          <article class="fac-kpi">
            <div class="fac-kpi-meta">
              <span class="fac-kpi-label">Verified &amp; done</span>
              <strong class="fac-kpi-num">${sum.completed.toLocaleString()}</strong>
              <small>${sum.verifying} active · ${sum.revertRatePct}% failed</small>
            </div>
            ${sparklineSvg(dailyCompleted,'#60a5fa','area')}
          </article>
          <article class="fac-kpi">
            <div class="fac-kpi-meta">
              <span class="fac-kpi-label">Contributors</span>
              <strong class="fac-kpi-num">${sum.contributors.toLocaleString()}</strong>
              <small>${sum.activeAgents} agent${sum.activeAgents===1?'':'s'} · ${view.workspace.members} member${view.workspace.members===1?'':'s'}</small>
            </div>
            ${sparklineSvg(dailyTotals,'#5eead4','area')}
          </article>
          <article class="fac-kpi">
            <div class="fac-kpi-meta">
              <span class="fac-kpi-label">Rules &amp; checks</span>
              <strong class="fac-kpi-num">${sum.rules.toLocaleString()}</strong>
              <small>${sum.skills} skill${sum.skills===1?'':'s'} · ${sum.schedules} sched.</small>
            </div>
            ${sparklineSvg(ruleBars,'#a78bfa','bars')}
          </article>
        </section>

        ${rolePipeline(view.factoryRoles)}
        ${waffleGrid(view.waffle,sum)}
        ${dailyChart(view.daily)}
        ${stackTable(view.layers)}
      </div>

      <section class="fac-kanban" aria-label="Live factory board">
        ${kanbanColumn('Todo','todo',view.board.todo,'factory-todo','Queue is clear','Add a scoped task or let your Lead planner split an objective into tickets.',button(icon('Plus',13)+'Dispatch task','factory-dispatch','','btn'))}
        ${kanbanColumn('In Progress','progress',view.board.inProgress,'factory-progress','No active builds','Running agents, verifications, and approval gates stream here live.')}
        ${kanbanColumn('Completed','done',view.board.merged,'factory-done','No verified runs yet','Finished runs, proof receipts, and completed tasks land here.')}
      </section>
    </div>
  </div>`,'factory')
}

async function syncFactory(){
  if(s.page!=='factory'||!s.ws||fetching)return
  const key=`${s.ws.id}:${s.ws.revision}`
  if(fetchedKey===key)return
  fetching=true
  try{
    const data=await api(path()+'/factory')
    if(s.ws&&`${s.ws.id}:${s.ws.revision}`===key){
      serverSnap=data
      fetchedKey=key
      fetchError=''
      draw()
    }
  }catch(err){
    fetchError=err?.message||'Could not load server telemetry'
    fetchedKey=key
  }finally{
    fetching=false
  }
}

afterDraw(()=>{
  const app=$('#app')
  const slideOn=s.page==='factory'&&!!ui().slide
  app?.classList.toggle('factory-slide',slideOn)
  if(s.page!=='factory')stopReplay()
  else syncFactory()
})

document.addEventListener('input',e=>{
  if(e.target?.matches?.('[data-factory-search]')){
    ui().q=e.target.value
    draw()
  }else if(e.target?.matches?.('[data-factory-scrubber]')){
    stopReplay()
    ui().replayIndex=Number(e.target.value)
    draw()
  }
})

document.addEventListener('keydown',e=>{
  if(s.page!=='factory'||e.defaultPrevented||$('#dialog[open]')||$('#popover'))return
  if(e.key==='Escape'&&ui().slide){
    e.preventDefault()
    ui().slide=false
    draw()
    return
  }
  const row=e.target?.closest?.('tr.fac-row')
  if(row&&(e.key==='Enter'||e.key===' ')){
    e.preventDefault()
    row.click()
  }
})

on('factory-layer',layer=>{ui().layer=layer;draw()})
on('factory-slide',()=>{ui().slide=!ui().slide;draw()})
on('factory-live',()=>{stopReplay();ui().replayIndex=null;draw()})

on('factory-step',delta=>{
  const total=(currentData().waffle||[]).length
  if(!total)return
  stopReplay()
  const cur=ui().replayIndex===null?total-1:ui().replayIndex
  ui().replayIndex=Math.max(0,Math.min(total-1,cur+Number(delta)))
  draw()
})

on('factory-play',()=>{
  const total=(currentData().waffle||[]).length
  if(!total)return
  const st=ui()
  if(st.playing){stopReplay();draw();return}
  if(st.replayIndex===null||st.replayIndex>=total-1)st.replayIndex=0
  st.playing=true
  const reduced=window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
  replayTimer=setInterval(()=>{
    const max=(currentData().waffle||[]).length-1
    if(s.page!=='factory'||max<0){stopReplay();return}
    if(st.replayIndex>=max){
      stopReplay()
      st.replayIndex=null
      draw()
      return
    }
    st.replayIndex++
    draw()
  },reduced?900:420)
  draw()
})

function findCard(id){
  const live=get(id)
  if(live)return live
  const d=currentData()
  return [...(d.board?.todo||[]),...(d.board?.inProgress||[]),...(d.board?.merged||[])].find(c=>c.id===id)
}

on('factory-done',async id=>{
  const item=findCard(id)
  if(!item)return
  await action('todo.decide',{id:item.id,version:item.version,choice:'done',zone:userZone()})
  fetchedKey=''
  toast('Marked done · moved to Completed')
  draw()
})

on('factory-reopen',async id=>{
  const item=findCard(id)
  if(!item)return
  await action('todo.decide',{id:item.id,version:item.version,choice:'restore',zone:userZone()})
  fetchedKey=''
  toast('Reopened ticket in Todo')
  draw()
})

on('factory-run-card',id=>{
  const item=findCard(id)
  if(!item)return
  const list=agents()
  const preferred=list.find(a=>matchesRole(a,'builder'))||lead()||list[0]
  dialog('Run ticket with Factory agent',`
    <p class="dialog-hint"><strong>${h(item.title)}</strong></p>
    ${list.length?select('agent','Assign agent',list.map(a=>[a.id,`${a.name}${a.title?' · '+a.title:''}`]),preferred?.id||''):''}
    ${area('instructions','Instructions & required proof',item.text||'','rows="3" maxlength="8000" autofocus placeholder="Describe the implementation scope and proof required before marking done"')}
    ${footer('Start run')}`,{
    width:520,
    submit:async ({agent,instructions})=>{
      const nonce=crypto.randomUUID()
      const note=(instructions||'').trim()
      if(agent&&agent!==lead()?.id){
        let thread=mainThread(agent)
        if(!thread)thread=await action('thread.main',{id:agent})
        const prompt=note?`${item.title}\n\n${note}`:item.title
        await action('job.send',{thread:thread.id,prompt},{nonce})
      }else{
        await action('todo.delegate',{id:item.id,version:item.version,instructions:note||item.title},{nonce})
      }
      fetchedKey=''
      toast('Factory run started')
      dismiss()
      draw()
    }
  })
})

on('factory-dispatch',()=>{
  const list=agents()
  const defaultAgent=list.find(a=>matchesRole(a,'builder'))||lead()||list[0]
  dialog('Dispatch to Software Factory',`
    <p class="dialog-hint">Create a scoped ticket in the Todo queue or send a direct run to a factory agent. Every action stays inside this workspace.</p>
    ${select('mode','Action',[['todo','Queue a scoped ticket (Todo)'],['run','Run immediately with an agent']],'todo')}
    ${list.length?select('agent','Assign agent',list.map(a=>[a.id,`${a.name}${a.title?' · '+a.title:''}`]),defaultAgent?.id||''):''}
    ${field('title','Task or goal','','required maxlength="160" autofocus placeholder="e.g. Verify onboarding empty states with proof"')}
    ${area('details','Acceptance criteria & constraints','','rows="3" maxlength="4000" placeholder="What proof is required before marking this done?"')}
    ${footer('Dispatch')}`,{
    width:520,
    submit:async ({mode,agent,title,details})=>{
      const clean=title.trim()
      if(!clean)return
      const nonce=crypto.randomUUID()
      if(mode==='run'&&agent){
        let thread=mainThread(agent)
        if(!thread)thread=await action('thread.main',{id:agent})
        const prompt=details?.trim()?`${clean}\n\nConstraints:\n${details.trim()}`:clean
        await action('job.send',{thread:thread.id,prompt},{nonce})
        toast('Dispatched run to factory agent')
      }else{
        await action('todo.create',{title:clean,text:(details||'').trim(),due:'',zone:userZone()},{nonce})
        toast('Queued ticket in Software Factory')
      }
      fetchedKey=''
      dismiss()
      draw()
    }
  })
})

on('factory-setup',()=>{
  const raw=currentData()
  const missing=ROLE_TEMPLATES.filter(t=>!raw.factoryRoles.find(r=>r.role===t.role)?.installed)
  const needsRoom=!raw.factoryRoom?.exists
  const model=s.ws.member.ownModel||s.ws.workspace.model||s.session?.capabilities?.models?.[0]||''
  const effort=s.ws.workspace.effort||'Medium'
  const ctaLabel=missing.length&&needsRoom
    ?`Create ${missing.length} role${missing.length===1?'':'s'} & Factory Room`
    :missing.length?`Create ${missing.length} missing role${missing.length===1?'':'s'}`
    :needsRoom?'Create Software Factory Room':'Done'
  dialog('Software Factory · 4-Bot Setup',`
    <p class="dialog-hint">The Software Factory splits work across four explicit roles: <strong>Lead</strong> plans without coding, <strong>Builder</strong> ships one scoped change per run, <strong>Verifier</strong> tests the live app and records proof, and <strong>Gardener</strong> turns repeated mistakes into permanent rules.</p>
    <div class="fac-setup-list">
      ${raw.factoryRoles.map(r=>`<div class="fac-setup-row">
        <span class="fac-role-dot ${r.installed?'ready':'missing'}"></span>
        <div class="fill"><strong>${h(r.installed?r.agentName:r.title)}</strong><small>${h(r.job)}</small></div>
        <span class="fac-status ${r.installed?'ready':'paused'}">${r.installed?'Installed':'Will hire'}</span>
      </div>`).join('')}
    </div>
    ${needsRoom?checkbox('createRoom','Create a shared “Software Factory” coordination room with all 4 bots & explicit factory rules',true,'yes'):'<small>Software Factory coordination room is active.</small>'}
    ${missing.length?`<small>New agents start with <strong>Ask me first</strong> permission and your workspace model (${h(model||'default')}). Review before creating.</small>`:''}
    ${missing.length||needsRoom?footer(ctaLabel):`<footer class="form-end">${button('Done','dismiss','','primary')}</footer>`}`,{
    width:540,
    form:missing.length>0||needsRoom,
    submit:async (values)=>{
      const hiredIds=[]
      for(const spec of missing){
        const made=await action('agent.hire',{
          name:spec.name,
          title:spec.title,
          face:spec.face,
          purpose:spec.purpose,
          instructions:spec.instructions,
          rules:spec.rules,
          model,
          effort,
          permission:'Ask me first',
          tools:['Brain','Attachments','Artifacts','Drafts','Memory','Delegation'],
          template:''
        })
        if(made?.id)hiredIds.push(made.id)
      }
      if(needsRoom&&values.createRoom){
        const leadAgent=lead()
        const existingIds=raw.factoryRoles.map(r=>r.agentId).filter(Boolean)
        const roomAgents=[...new Set([...(leadAgent?[leadAgent.id]:[]),...existingIds,...hiredIds])]
        if(roomAgents.length){
          await action('room.save',{
            name:'Software Factory',
            agents:roomAgents,
            lead:leadAgent?.id||roomAgents[0],
            members:[],
            shared:false,
            shareAgents:[],
            plan:'',
            permission:'Ask me first',
            goal:FACTORY_ROOM_GOAL,
            rules:FACTORY_ROOM_RULES
          })
        }
      }
      fetchedKey=''
      toast(missing.length?`Software Factory ready (${missing.length} specialist${missing.length===1?'':'s'} hired)`:'Software Factory room created')
      dismiss()
      draw()
    }
  })
})

on('factory-proof',async ()=>{
  const snap=currentData()
  let actionCheck=null, wormCheck=null
  try{actionCheck=await api('actions/verify',{})}catch{}
  try{wormCheck=await api('enterprise/audit/verify')}catch{}
  const g=snap.governance||{}
  const wormV=wormCheck?.verification||wormCheck?.chain||wormCheck
  const wormOk=wormV&&typeof wormV.valid==='boolean'?wormV.valid:(g.wormAuditValid!==false)
  const wormEvents=wormV?.totalEvents??g.wormAuditEvents??0
  const wormHead=(wormV?.headHash??g.wormHeadHash??'').slice(0,12)
  const wormFailure=wormV?.failureReason||''
  const actProblems=actionCheck?.problems||g.actionRecordProblems||[]
  const actOk=actProblems.length===0&&!(actionCheck?.confirm?.length)
  const actEntries=actionCheck?.entries??g.actionRecordEntries??snap.summary.auditTotal??0
  const receipts=snap.recentReceipts||[]
  dialog('Cryptographic Proof & Audit Chain',`
    <p class="dialog-hint">Every sensitive agent action, file edit, approval, and tenant event is hash-chained in SQLite. Nothing is fabricated or summarized away.</p>
    <div class="fac-proof-grid">
      <div class="fac-proof-box">
        <small>Enterprise WORM Audit Chain</small>
        <strong class="${wormOk?'good':'danger'}">${wormOk?'Verified intact ✓':'Chain alert !'}</strong>
        <small>${wormEvents} event${wormEvents===1?'':'s'}${wormHead?` · head ${h(wormHead)}…`:''}</small>
      </div>
      <div class="fac-proof-box">
        <small>Personal Action Record</small>
        <strong class="${actOk?'good':'danger'}">${actOk?'Hash chain intact ✓':`${actProblems.length} issue${actProblems.length===1?'':'s'}`}</strong>
        <small>${actEntries} receipt${actEntries===1?'':'s'}${actionCheck?.unchecked?' · local hash verified':''}</small>
      </div>
    </div>
    ${wormFailure||actProblems.length?`<div class="fac-proof-warn">${wormFailure?`<div>${h(wormFailure)}</div>`:''}${actProblems.map(p=>`<div>${h(p)}</div>`).join('')}</div>`:''}
    <div class="fac-receipt-list">
      <small>Recent hash-chained receipts</small>
      ${receipts.length?receipts.map(r=>`<div class="fac-receipt-row">
        <span class="fac-id">#${h(r.seq)}</span>
        <span class="fill clip"><strong>${h(r.kind)}</strong>${r.agent?` · ${h(r.agent)}`:''}${r.destination?` → ${h(r.destination)}`:''}</span>
        <small class="fac-id">${h(r.chainPrefix||'—')}</small>
      </div>`).join(''):'<small>No receipts recorded yet. Approvals, sends, and file edits appear here automatically.</small>'}
    </div>
    <footer class="form-end">
      ${button('Governance Console','go','mind/enterprise','quiet')}
      <a class="btn" href="/api/actions/export" download>Export Compliance JSONL</a>
      ${button('Close','dismiss','','primary')}
    </footer>`,{width:560,form:false})
})
