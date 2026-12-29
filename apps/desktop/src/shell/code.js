import {s,path,draw,afterDraw} from './state.js'
import {api,del} from './api.js'
import {frame} from './shell.js'
import {icon} from './icons.js'
import {$,on,h,button,ib,dialog,field,area,select,checkbox,footer,toast,dismiss} from './ui.js'

let fetchedWs='', loading=false, unavailableMsg='', repos=[], worktrees=[], clis=[]
let diffFor='', diffLoading=false, diffError='', diffData=null
let termFor='', termLoading=false, termError='', termData=null
let pollTimer=null

function ui(){
  return s.filters.code??={selectedId:'',tab:'diff',diffMode:'unified',activeFile:'',cmdInput:''}
}

function stopPoll(){
  if(pollTimer){clearInterval(pollTimer);pollTimer=null}
}

function selectedWorktree(){
  const st=ui()
  if(st.selectedId){
    const hit=worktrees.find(w=>w.id===st.selectedId)
    if(hit)return hit
  }
  return worktrees[0]||null
}

function tokenizeCommand(raw){
  const parts=[]
  let cur='', quote=''
  for(const ch of String(raw||'').trim()){
    if(quote){
      if(ch===quote)quote=''
      else cur+=ch
    }else if(ch==='"'||ch==="'"){
      quote=ch
    }else if(/\s/.test(ch)){
      if(cur){parts.push(cur);cur=''}
    }else{
      cur+=ch
    }
  }
  if(cur)parts.push(cur)
  return {program:parts[0]||'',args:parts.slice(1)}
}

async function fetchWorktrees(force=false){
  if(s.page!=='code'||!s.ws)return
  const wid=s.ws.id
  if(!force&&(loading||fetchedWs===wid))return
  loading=true
  if(force)draw()
  try{
    const data=await api(path()+'/worktrees')
    if(!s.ws||s.ws.id!==wid)return
    fetchedWs=wid
    if(data&&data.available===false){
      unavailableMsg=data.detail||'Parallel git worktrees are unavailable in this environment.'
      repos=[];worktrees=[];clis=[];diffData=null;termData=null
    }else{
      unavailableMsg=''
      repos=Array.isArray(data?.repos)?data.repos:[]
      worktrees=Array.isArray(data?.worktrees)?data.worktrees:[]
      clis=Array.isArray(data?.clis)?data.clis:[]
      const st=ui()
      if(!worktrees.some(w=>w.id===st.selectedId)){
        st.selectedId=worktrees[0]?.id||''
        diffFor='';termFor='';diffData=null;termData=null
      }
    }
  }catch(err){
    if(!s.ws||s.ws.id!==wid)return
    fetchedWs=wid
    unavailableMsg=err?.message||'Could not load local git worktrees.'
    repos=[];worktrees=[];clis=[];diffData=null;termData=null
  }finally{
    loading=false
    draw()
    const wt=selectedWorktree()
    if(wt&&!unavailableMsg){
      void fetchDetails(wt.id,true)
    }
  }
}

async function fetchDetails(id,force=false){
  if(!id||s.page!=='code'||!s.ws||unavailableMsg)return
  const st=ui()
  if(st.tab==='terminal'){
    await fetchTerminal(id,force)
  }else{
    await fetchDiff(id,force)
  }
}

async function fetchDiff(id,force=false){
  if(!id||(diffLoading&&diffFor===id)||(!force&&diffFor===id&&diffData))return
  diffFor=id;diffLoading=true;diffError=''
  try{
    const data=await api(`${path()}/worktrees/${encodeURIComponent(id)}/diff`)
    if(selectedWorktree()?.id===id){
      diffData=data&&Array.isArray(data.files)?data:{worktreePath:'',branch:'',totalFiles:0,totalAdditions:0,totalDeletions:0,files:[]}
      const st=ui()
      if(st.activeFile&&!diffData.files.some(f=>f.path===st.activeFile))st.activeFile=''
    }
  }catch(err){
    if(selectedWorktree()?.id===id){
      diffError=err?.message||'Could not load git diff.'
      diffData=null
    }
  }finally{
    diffLoading=false
    draw()
  }
}

async function fetchTerminal(id,force=false){
  if(!id||(termLoading&&termFor===id)||(!force&&termFor===id&&termData))return
  termFor=id;termLoading=true;termError=''
  try{
    const data=await api(`${path()}/worktrees/${encodeURIComponent(id)}/terminal`)
    if(selectedWorktree()?.id===id){
      termData=data&&Array.isArray(data.lines)?data:{worktreeId:id,running:false,program:'',args:[],exitCode:null,lines:[]}
      const wt=worktrees.find(w=>w.id===id)
      if(wt)wt.running=!!termData.running
      syncPolling()
    }
  }catch(err){
    if(selectedWorktree()?.id===id){
      termError=err?.message||'Could not load terminal output.'
    }
  }finally{
    termLoading=false
    draw()
  }
}

function syncPolling(){
  const wt=selectedWorktree()
  const active=s.page==='code'&&ui().tab==='terminal'&&!!wt&&!!termData?.running
  if(!active){stopPoll();return}
  if(!pollTimer){
    pollTimer=setInterval(()=>{
      const cur=selectedWorktree()
      if(s.page!=='code'||!cur||!termData?.running){stopPoll();return}
      void fetchTerminal(cur.id,true)
    },1500)
  }
}

function pairSplitLines(lines){
  const rows=[]
  let i=0
  while(i<lines.length){
    const cur=lines[i]
    if(cur.kind==='context'){
      rows.push([cur,cur])
      i++
    }else{
      const dels=[], adds=[]
      while(i<lines.length&&lines[i].kind==='del'){dels.push(lines[i]);i++}
      while(i<lines.length&&lines[i].kind==='add'){adds.push(lines[i]);i++}
      const len=Math.max(dels.length,adds.length)
      for(let j=0;j<len;j++){
        rows.push([dels[j]||null,adds[j]||null])
      }
    }
  }
  return rows
}

function renderUnifiedHunk(hunk){
  return `<div class="code-hunk">
    <div class="code-hunk-head">${h(hunk.header||'')}</div>
    <table class="code-diff-table"><tbody>
      ${(hunk.lines||[]).map(line=>{
        const mark=line.kind==='add'?'+':line.kind==='del'?'−':' '
        return `<tr class="code-line ${h(line.kind)}">
          <td class="code-ln">${line.oldLine??''}</td>
          <td class="code-ln">${line.newLine??''}</td>
          <td class="code-sign">${mark}</td>
          <td class="code-text"><code>${h(line.text)}</code></td>
        </tr>`
      }).join('')}
    </tbody></table>
  </div>`
}

function renderSplitHunk(hunk){
  const pairs=pairSplitLines(hunk.lines||[])
  return `<div class="code-hunk">
    <div class="code-hunk-head">${h(hunk.header||'')}</div>
    <table class="code-diff-table split"><tbody>
      ${pairs.map(([left,right])=>`<tr class="code-split-row">
        <td class="code-ln ${left?h(left.kind):'empty'}">${left?.oldLine??''}</td>
        <td class="code-text ${left?h(left.kind):'empty'}"><code>${h(left?.text??'')}</code></td>
        <td class="code-ln ${right?h(right.kind):'empty'}">${right?.newLine??''}</td>
        <td class="code-text ${right?h(right.kind):'empty'}"><code>${h(right?.text??'')}</code></td>
      </tr>`).join('')}
    </tbody></table>
  </div>`
}

function renderDiffView(wt){
  const st=ui()
  if(diffLoading&&!diffData){
    return `<div class="code-state" role="status">Inspecting git diff for ${h(wt.branch)}…</div>`
  }
  if(diffError){
    return `<div class="code-error" role="alert">${h(diffError)} ${button('Retry','code-refresh','','btn')}</div>`
  }
  const files=diffData?.files||[]
  const shown=st.activeFile?files.filter(f=>f.path===st.activeFile):files
  return `<div class="code-diff-view">
    <div class="code-diff-bar">
      <div class="segment" role="group" aria-label="Diff layout">
        ${button('Unified','code-diff-mode','unified',st.diffMode!=='split'?'selected':'',`aria-pressed="${st.diffMode!=='split'}"`)}
        ${button(icon('Columns2',13)+'Side-by-side','code-diff-mode','split',st.diffMode==='split'?'selected':'',`aria-pressed="${st.diffMode==='split'}"`)}
      </div>
      <div class="code-diff-stats">
        <span>${Number(diffData?.totalFiles||files.length)} file${files.length===1?'':'s'}</span>
        <span class="code-add-stat">+${Number(diffData?.totalAdditions||0)}</span>
        <span class="code-del-stat">−${Number(diffData?.totalDeletions||0)}</span>
      </div>
      <div class="fill"></div>
      ${files.length?button(icon('Check',13)+'Review & Commit','code-commit','','primary code-btn'):''}
    </div>
    ${files.length>1?`<div class="code-file-pills" role="group" aria-label="Filter changed files">
      ${button(`All (${files.length})`,'code-file','','code-file-pill'+(!st.activeFile?' active':''),`aria-pressed="${!st.activeFile}"`)}
      ${files.map(f=>button(`<span class="clip">${h(f.path)}</span><small class="code-add-stat">+${f.additions}</small><small class="code-del-stat">−${f.deletions}</small>`,'code-file',f.path,'code-file-pill'+(st.activeFile===f.path?' active':''),`aria-pressed="${st.activeFile===f.path}"`)).join('')}
    </div>`:''}
    ${!shown.length
      ?`<div class="code-clean">
          ${icon('ShieldCheck',22)}
          <strong>Working tree is clean on ${h(wt.branch)}</strong>
          <p>Run tests, inspect git status, or launch a coding CLI in the Terminal tab to produce reviewable diffs here.</p>
          ${button(icon('SquareTerminal',14)+'Open Terminal','code-tab','terminal','btn')}
        </div>`
      :`<div class="code-files-stack">
          ${shown.map(f=>`<article class="code-file-card">
            <header class="code-file-head">
              ${icon('FileCode',14)}
              <strong class="code-file-path clip">${h(f.path)}</strong>
              <span class="code-status-tag ${h(f.status)}">${h(f.status)}</span>
              <span class="code-add-stat">+${f.additions}</span>
              <span class="code-del-stat">−${f.deletions}</span>
              <span class="fill"></span>
              ${button(icon('RotateCcw',12)+'Revert','code-revert',f.path,'code-mini-btn',`aria-label="Revert ${h(f.path)}"`)}
            </header>
            ${f.binary
              ?'<div class="code-binary">Binary file changed — preview unavailable.</div>'
              :(f.hunks||[]).length
                ?(f.hunks||[]).map(hk=>st.diffMode==='split'?renderSplitHunk(hk):renderUnifiedHunk(hk)).join('')
                :'<div class="code-binary">File mode or empty content change.</div>'}
          </article>`).join('')}
        </div>`}
  </div>`
}

function renderTerminalView(wt){
  const st=ui()
  const lines=termData?.lines||[]
  const running=!!termData?.running
  return `<div class="code-term-pane">
    <div class="code-cli-bar" role="group" aria-label="Detected local coding CLIs">
      <span class="code-cli-label">BYOS Coding CLIs:</span>
      ${clis.length?clis.map(cli=>cli.available
        ?button(`${icon('Terminal',12)}<span>${h(cli.id)}</span><small>Launch</small>`,'code-launch-cli',cli.id,'code-cli-chip ready')
        :cli.blockedByPolicy
        ?`<span class="code-cli-chip missing" title="Disabled while on-device-only privacy mode is active">${h(cli.id)} · Blocked (on-device only)</span>`
        :`<span class="code-cli-chip missing" title="${h(`${cli.command} not found on PATH`)}">${h(cli.id)} · Not installed</span>`).join('')
        :'<small class="code-muted">No external coding CLIs detected on PATH.</small>'}
    </div>
    ${termError?`<div class="code-error" role="alert">${h(termError)}</div>`:''}
    <div class="code-term-status">
      <span class="code-term-dot ${running?'busy':'idle'}"></span>
      <span>${running?`Running ${h(termData.program)} ${h((termData.args||[]).join(' '))}`
        :termData?.program?`Last command: ${h(termData.program)} ${h((termData.args||[]).join(' '))} (exit ${termData.exitCode??'—'})`
        :`Terminal ready in ${h(wt.branch)}`}</span>
      <span class="fill"></span>
      ${running?button(icon('CircleStop',13)+'Stop','code-stop','','btn danger code-btn'):''}
    </div>
    <div class="code-term-log" data-scroll="code-term-log" role="log" aria-live="polite">
      ${lines.length
        ?lines.map(l=>`<div class="code-term-line ${h(l.stream)}"><span class="code-term-seq">${l.seq}</span><code>${h(l.text)}</code></div>`).join('')
        :`<div class="code-term-empty">Run an allowlisted command (git, cargo, pnpm, npm, pytest, rg…) or launch an installed CLI above. Every run is logged to the tamper-evident Action Record.</div>`}
    </div>
    <div class="code-term-input-bar">
      <label class="code-cmd-field">${icon('Terminal',14)}<input type="text" data-code-cmd-input data-focus="code-cmd-input" placeholder="Run in worktree (e.g. git status --short, cargo test, pnpm test)" value="${h(st.cmdInput||'')}" aria-label="Command to run in worktree"></label>
      ${button(icon('Play',13)+'Run','code-run-cmd','','primary code-btn',running?'disabled':'')}
    </div>
  </div>`
}

function sidebarHtml(){
  const wt=selectedWorktree()
  return `<div class="code-side">
    <header class="code-side-head">
      <div class="flex">${icon('GitBranch',16)}<h2>Code</h2></div>
      <div class="flex">
        ${ib('RefreshCw','Refresh worktrees','code-refresh','','code-icon-btn',15)}
        ${repos.length?button(icon('Plus',13)+'New','code-new','','btn code-btn'):''}
      </div>
    </header>
    ${repos.length?`<div class="code-section">
      <div class="code-section-title">Approved Repos (${repos.length})</div>
      <div class="code-repo-list">
        ${repos.map(r=>`<div class="code-repo-row">
          ${icon('GitFork',13)}
          <span class="fill clip"><strong>${h(r.name)}</strong> <small>${h(r.branch)}</small></span>
          ${r.dirtyCount?`<span class="code-dirty-pill">${r.dirtyCount}</span>`:''}
        </div>`).join('')}
      </div>
    </div>`:''}
    <div class="code-section fill-col">
      <div class="code-section-title">Parallel Worktrees (${worktrees.length})</div>
      <div class="code-wt-list" data-scroll="code-wt-list">
        ${worktrees.length?worktrees.map(item=>{
          const active=wt?.id===item.id
          return `<div class="code-wt-row ${active?'active':''}">
            <button type="button" class="code-wt-btn" data-cmd="code-select" data-key="${h(item.id)}" aria-pressed="${active}">
              <span class="code-wt-top">
                <span class="code-wt-dot ${item.running?'busy':item.dirtyCount?'dirty':'clean'}"></span>
                <strong class="clip">${h(item.branch)}</strong>
                <span class="code-wt-tag">${item.isMain?'Main':item.isManaged?'Isolated':'Linked'}</span>
              </span>
              <span class="code-wt-meta">
                <span class="clip">${h(item.repoLabel||item.repoName)}</span>
                <span>·</span>
                <span class="code-sha">${h((item.headSha||'').slice(0,7)||'HEAD')}</span>
                ${item.dirtyCount?`<span class="code-dirty-pill">${item.dirtyCount} mod</span>`:''}
                ${item.hasContextFile?'<span class="code-ctx-pill">Hindsight</span>':''}
              </span>
            </button>
            ${item.isManaged&&!item.isMain?ib('Trash2',`Remove worktree ${item.branch}`,'code-delete',item.id,'code-wt-del',14):''}
          </div>`
        }).join(''):`<div class="code-side-empty">${loading?'Scanning local repositories…':'No active worktrees.'}</div>`}
      </div>
    </div>
  </div>`
}

export function codePage(){
  const st=ui()
  const wt=selectedWorktree()
  const mainBody=unavailableMsg
    ?`<div class="code-empty">
        ${icon('Lock',28)}
        <h2>Worktrees unavailable here</h2>
        <p>${h(unavailableMsg)}</p>
        <div class="code-empty-actions">
          ${button(icon('RefreshCw',14)+'Retry','code-refresh','','btn')}
          ${button(icon('Factory',14)+'Open Software Factory','go','factory','primary')}
        </div>
      </div>`
    :!repos.length&&!loading
    ?`<div class="code-empty">
        ${icon('GitBranch',28)}
        <h2>No connected git repositories</h2>
        <p>Approve a local git repository folder in Brain → Folders to spin up parallel Orca/T3 git worktrees, inspect live side-by-side diffs, and run allowlisted terminals.</p>
        <div class="code-empty-actions">
          ${button(icon('Plus',14)+'Connect local folder','go','brain/folders','primary')}
          ${button(icon('RefreshCw',14)+'Refresh','code-refresh','','btn')}
        </div>
      </div>`
    :!wt
    ?`<div class="code-empty" role="status">
        ${icon('GitBranch',26)}
        <h2>${loading?'Loading repositories and worktrees…':'Select or create a worktree'}</h2>
        ${repos.length?button(icon('Plus',14)+'New isolated worktree','code-new','','primary'):''}
      </div>`
    :`<div class="code-main">
        <header class="code-header">
          <div class="code-head-title">
            ${icon('GitBranch',18)}
            <div class="code-head-meta">
              <div class="code-head-row">
                <h1>${h(wt.branch)}</h1>
                <span class="code-wt-tag">${wt.isMain?'Main checkout':'Isolated worktree'}</span>
                ${wt.hasContextFile?'<span class="code-ctx-pill">Hindsight Context</span>':''}
              </div>
              <small class="clip" title="${h(wt.path)}">${h(wt.repoLabel||wt.repoName)} · ${h((wt.headSha||'').slice(0,7)||'HEAD')} · ${h(wt.path)}</small>
            </div>
          </div>
          <div class="code-head-actions">
            <div class="segment" role="group" aria-label="Workspace view">
              ${button(icon('Columns2',13)+'Diff','code-tab','diff',st.tab!=='terminal'?'selected':'',`aria-pressed="${st.tab!=='terminal'}"`)}
              ${button(icon('SquareTerminal',13)+'Terminal','code-tab','terminal',st.tab==='terminal'?'selected':'',`aria-pressed="${st.tab==='terminal'}"`)}
            </div>
            ${button(icon('Plus',13)+'New worktree','code-new','','btn code-btn')}
            ${ib('RefreshCw','Refresh','code-refresh','','code-icon-btn',15)}
          </div>
        </header>
        <div class="code-workspace-body" data-scroll="code-main-body">
          ${st.tab==='terminal'?renderTerminalView(wt):renderDiffView(wt)}
        </div>
      </div>`

  return frame(sidebarHtml(),`<div class="code-shell">${mainBody}</div>`,'code')
}

afterDraw(()=>{
  if(s.page==='code'){
    void fetchWorktrees(false)
    syncPolling()
  }else{
    stopPoll()
  }
})

document.addEventListener('input',e=>{
  if(e.target?.matches?.('[data-code-cmd-input]')){
    ui().cmdInput=e.target.value
  }
})

document.addEventListener('keydown',e=>{
  if(s.page!=='code'||e.defaultPrevented||$('#dialog[open]')||$('#popover'))return
  if(e.target?.matches?.('[data-code-cmd-input]')&&e.key==='Enter'){
    e.preventDefault()
    void runTypedCommand()
  }
})

async function runTypedCommand(){
  const wt=selectedWorktree()
  if(!wt)return
  const raw=(ui().cmdInput||'').trim()
  if(!raw){toast('Enter an allowlisted command to run');return}
  const {program,args}=tokenizeCommand(raw)
  if(!program)return
  termError=''
  try{
    const res=await api(`${path()}/worktrees/${encodeURIComponent(wt.id)}/run`,{program,args})
    termData=res?.terminal||termData
    termFor=wt.id
    wt.running=!!termData?.running
    ui().cmdInput=''
    syncPolling()
    draw()
  }catch(err){
    termError=err?.message||'Could not run command.'
    draw()
  }
}

on('code-refresh',()=>{
  diffFor='';termFor=''
  void fetchWorktrees(true)
})

on('code-select',id=>{
  const st=ui()
  st.selectedId=id
  st.activeFile=''
  diffFor='';termFor='';diffData=null;termData=null;diffError='';termError=''
  draw()
  void fetchDetails(id,true)
})

on('code-tab',tab=>{
  const st=ui()
  st.tab=tab==='terminal'?'terminal':'diff'
  draw()
  const wt=selectedWorktree()
  if(wt)void fetchDetails(wt.id,true)
})

on('code-diff-mode',mode=>{
  ui().diffMode=mode==='split'?'split':'unified'
  draw()
})

on('code-file',filePath=>{
  const st=ui()
  st.activeFile=st.activeFile===filePath?'':filePath
  draw()
})

on('code-run-cmd',()=>runTypedCommand())

on('code-stop',async ()=>{
  const wt=selectedWorktree()
  if(!wt)return
  const res=await api(`${path()}/worktrees/${encodeURIComponent(wt.id)}/stop`,{})
  termData=res?.terminal||termData
  wt.running=false
  stopPoll()
  toast('Stopped worktree command')
  draw()
})

function clearWorkspaceState(){
  stopPoll()
  fetchedWs=''
  unavailableMsg=''
  repos=[]
  worktrees=[]
  clis=[]
  diffFor=''
  diffData=null
  diffError=''
  termFor=''
  termData=null
  termError=''
}

window.addEventListener('workspace-changing',clearWorkspaceState)
window.addEventListener('mercury-tenant-switched',clearWorkspaceState)

function cliArgsFor(cliId,prompt){
  if(cliId==='claude-code'||cliId==='claude')return ['-p',prompt]
  if(cliId==='codex')return ['exec',prompt]
  if(cliId==='gemini-cli'||cliId==='gemini')return ['-p',prompt]
  if(cliId==='opencode')return ['run',prompt]
  return [prompt]
}

on('code-launch-cli',cliId=>{
  const wt=selectedWorktree()
  const cli=clis.find(c=>c.id===cliId&&c.available)
  if(!wt||!cli)return
  dialog(`Launch ${cli.id} in ${wt.branch}`,`
    <p class="dialog-hint">Runs <strong>${h(cli.command)}</strong> inside isolated worktree <code>${h(wt.branch)}</code>. Every run is recorded in the Action Record.</p>
    ${area('prompt','Prompt or task','','rows="3" required autofocus placeholder="Describe the scoped change or verification task…"')}
    ${footer(`Run ${cli.id}`)}`,{
    width:520,
    submit:async ({prompt})=>{
      const clean=(prompt||'').trim()
      if(!clean)return
      const args=cliArgsFor(cli.id,clean)
      const res=await api(`${path()}/worktrees/${encodeURIComponent(wt.id)}/run`,{program:cli.command,args})
      termData=res?.terminal||termData
      termFor=wt.id
      wt.running=!!termData?.running
      dismiss()
      syncPolling()
      draw()
    }
  })
})

on('code-new',()=>{
  if(!repos.length){toast('Connect a local git repository first');return}
  dialog('New Parallel Git Worktree',`
    <p class="dialog-hint">Creates an isolated git worktree under <code>.mercury-worktrees/</code> without touching your main checkout. Optional Hindsight context is written to <code>.mercury-context.md</code> (git-ignored).</p>
    ${select('repo','Approved repository',repos.map(r=>[r.name,`${r.name} (${r.branch})`]),repos[0].name)}
    ${field('branch','New branch name','','required maxlength="120" autofocus placeholder="e.g. feat/hindsight-cache"')}
    ${field('baseRef','Base branch or ref (optional)','','maxlength="120" placeholder="Leave blank for current HEAD"')}
    ${field('contextQuery','Pre-inject Hindsight Context Pack (optional)','','maxlength="400" placeholder="e.g. vault cache invalidation & tenant isolation"')}
    ${footer('Create worktree')}`,{
    width:520,
    submit:async ({repo,branch,baseRef,contextQuery})=>{
      const cleanBranch=(branch||'').trim()
      if(!cleanBranch)return
      const res=await api(path()+'/worktrees',{
        repo,
        branch:cleanBranch,
        ...(baseRef?.trim()?{baseRef:baseRef.trim()}:{}),
        ...(contextQuery?.trim()?{contextQuery:contextQuery.trim()}:{})
      })
      const created=res?.worktree
      if(created?.id){
        ui().selectedId=created.id
        ui().tab='diff'
      }
      dismiss()
      toast(`Created worktree ${cleanBranch}`)
      diffFor='';termFor=''
      await fetchWorktrees(true)
    }
  })
})

on('code-revert',filePath=>{
  const wt=selectedWorktree()
  if(!wt||!filePath)return
  dialog('Revert file in worktree',`
    <p class="dialog-hint">Discard uncommitted changes to <strong>${h(filePath)}</strong> in worktree <code>${h(wt.branch)}</code>? This cannot be undone.</p>
    ${footer('Revert file','Cancel')}`,{
    width:460,
    init:box=>$('button[type="submit"]',box)?.classList.add('danger'),
    submit:async ()=>{
      await api(`${path()}/worktrees/${encodeURIComponent(wt.id)}/revert`,{path:filePath})
      dismiss()
      toast(`Reverted ${filePath}`)
      await fetchDiff(wt.id,true)
    }
  })
})

on('code-commit',()=>{
  const wt=selectedWorktree()
  if(!wt)return
  const files=diffData?.files||[]
  const hint=wt.isMain
    ?`Review staged files and commit directly on your main checkout branch <strong>${h(wt.branch)}</strong>.`
    :`Review staged files and commit directly on isolated branch <strong>${h(wt.branch)}</strong>. Never mutates main.`
  dialog(`Review & Commit · ${wt.branch}`,`
    <p class="dialog-hint">${hint}</p>
    ${field('message','Commit message','','required maxlength="200" autofocus placeholder="feat: concise summary of verified change"')}
    ${files.length?`<div class="code-commit-files">
      <small>Files to include</small>
      ${files.map(f=>checkbox(`file:${f.path}`,`${h(f.path)} (+${f.additions} / −${f.deletions})`,true,'yes')).join('')}
    </div>`:'<small>All modified files in this worktree will be staged.</small>'}
    ${footer('Commit changes')}`,{
    width:520,
    submit:async values=>{
      const message=(values.message||'').trim()
      if(!message)return
      const picked=files.length?files.filter(f=>values[`file:${f.path}`]).map(f=>f.path):[]
      if(files.length&&!picked.length){
        toast('Select at least one file to commit.',true)
        return
      }
      const res=await api(`${path()}/worktrees/${encodeURIComponent(wt.id)}/commit`,{message,files:picked})
      const sha=(res?.receipt?.sha||'').slice(0,8)
      dismiss()
      toast(sha?`Committed ${sha} on ${wt.branch}`:`Committed changes on ${wt.branch}`)
      diffFor=''
      await fetchWorktrees(true)
    }
  })
})

on('code-delete',id=>{
  const wt=worktrees.find(w=>w.id===id)
  if(!wt||!wt.isManaged)return
  dialog('Remove isolated worktree',`
    <p class="dialog-hint">Remove Mercury-managed worktree <strong>${h(wt.branch)}</strong>? Any active terminal command will be stopped first.</p>
    ${footer('Remove worktree','Cancel')}`,{
    width:460,
    init:box=>$('button[type="submit"]',box)?.classList.add('danger'),
    submit:async ()=>{
      await del(`${path()}/worktrees/${encodeURIComponent(wt.id)}`)
      if(ui().selectedId===wt.id)ui().selectedId=''
      dismiss()
      toast(`Removed worktree ${wt.branch}`)
      diffFor='';termFor=''
      await fetchWorktrees(true)
    }
  })
})
