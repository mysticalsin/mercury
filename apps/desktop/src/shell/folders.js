import {s,get,all,mine,action,navigate,afterDraw,draw,refresh} from './state.js'
import {api,apiPatch,apiDelete} from './api.js'
import {can,pickFolder,reveal,unavailable} from '../native.ts'
import {summary,line} from './brain-data.js'
import {skipped} from './folder-picker.js'
import {ValidationError} from './validation.js'
import {icon} from './icons.js'
import {h,button,dialog,field,checked,footer,ib,on,fire,menu,row,rev,disabled,date,clock,select,confirmAction,toast} from './ui.js'

const locations=()=>s.session?.capabilities?.folders||[]
const online=plan=>locations().includes(plan.name)
const time=value=>value?date(value)+' · '+clock(value):'Not scanned yet'
const state=plan=>plan.paused?'Paused':!online(plan)?'Needs attention':plan.status
const existing=()=>new Set(all('folder').map(folder=>folder.name))
const available=()=>locations().filter(name=>!existing().has(name))
export function folderStatus(){
  const plans=all('folder')
  return plans.some(item=>state(item)==='Needs attention')?'Needs attention':
    plans.length===1?state(plans[0]):plans.length?'Connected':'Not synced'
}
on('folder-source',()=>navigate('brain/folders'))

async function loadConfiguredFolders(redraw=true){
  const slot=s.filters.configuredFolders=s.filters.configuredFolders||{busy:false,list:null,error:''}
  if(slot.busy)return
  slot.busy=true
  try{
    const res=await api('folders/configured')
    slot.list=Array.isArray(res?.folders)?res.folders:[]
    slot.error=''
  }catch(error){
    slot.list=slot.list||[]
    slot.error=error?.message||''
  }finally{
    slot.busy=false
    if(redraw&&s.page==='brain'&&s.id==='folders')draw()
  }
}

afterDraw(()=>{
  if(s.page==='brain'&&s.id==='folders'&&s.ws){
    if(!s.filters.configuredFolders)loadConfiguredFolders(true)
  }else{
    delete s.filters.configuredFolders
  }
})

function configuredSection(){
  const slot=s.filters.configuredFolders
  const items=slot?.list||[]
  if(!items.length){
    return `<div class="card stack"><p class="dialog-hint">Add a dedicated folder from this computer to sync selected files into your private Brain. Sensitive folders and your Notes vault stay excluded.</p></div>`
  }
  return `<h3>Enabled on this computer</h3><div class="card stack">${items.map(item=>{
    const badges=[item.allowSave?'Saves allowed (asks first)':'Read-only',item.fromCli?'Started from CLI':'',item.exists?'':'Missing on disk'].filter(Boolean).join(' · ')
    const connected=existing().has(item.label)
    return `<div class="line wrap">
      <div class="fill"><b>${h(item.label)}</b><small>${h(item.path)}</small><small>${h(badges)}</small></div>
      <div class="flex wrap">
        ${!connected&&item.exists?button('Choose files','folder-preview',item.label,'btn'):''}
        ${can('reveal')&&item.exists?ib('FolderOpen','Show in Finder','folder-reveal',item.path):''}
        ${!item.fromCli?button(item.allowSave?'Turn off saves':'Allow saves','folder-toggle-save',item.label+'|'+(item.allowSave?'0':'1'),'quiet'):''}
        ${!item.fromCli?ib('Trash2','Remove '+item.label,'folder-config-remove',item.label):''}
      </div>
    </div>`
  }).join('')}</div>`
}

export function folderList(){
  const plans=all('folder')
  const snapshots=all('source').filter(i=>i.folder&&!i.folderId)
  return `<div class="brain-upkeep source-catalog folder-hub">
    ${button(icon('ChevronLeft',14)+'Sources','go','brain/sources','quiet')}
    ${summary('Folders on this computer','Selected files sync into your private Brain while the local app is running.')}
    <div class="flex wrap">
    ${button(icon('FolderPlus',15)+'Add folder from this computer','folder-config-add','','btn')}
    ${available().length?button(icon('Plus',15)+'Connect folder','folder-connect','','btn'):''}
    ${button('Import a snapshot','folder-snapshot','','quiet')}</div>
    ${configuredSection()}
    ${plans.length?'<h3>Connected to this workspace</h3>':''}
    ${plans.map(plan=>line('Folder',plan.name,Object.keys(plan.manifest).length+' files · '+time(plan.checked),'go','brain/folder/'+plan.id,`<small>${h(state(plan))}</small>`)).join('')}
    ${plans.length?'':'<p class="upkeep-empty">No folders synced to this workspace yet.</p>'}
    ${snapshots.length?'<h3>Saved copies</h3>'+snapshots.map(src=>line('FileText',src.title,src.folder,'source',src.id)).join(''):''}
    </div>`
}

on('folder-reveal',path=>{
  if(path)void reveal(path)
})

on('folder-config-add',()=>{
  const browse=can('pickFolder')?`<div class="flex"><button type="button" class="quiet" data-pick-folder>${icon('FolderOpen',14)} Choose folder…</button></div>`:''
  const form=dialog('Add a folder from this computer',`
    <p class="dialog-hint">Choose a dedicated folder on this computer. Settings stay local to this machine and never sync inside your Notes vault.</p>
    ${browse}
    ${field('path','Folder path','','placeholder="/Users/you/Documents/Board" required autofocus')}
    ${field('label','Display label','','placeholder="Board" maxlength="63" required')}
    <label class="toggle-line"><input type="checkbox" name="allowSave" ${checked(false)}> Allow agents to propose saving new files here (asks for approval every time)</label>
    ${footer('Add folder')}`,{
    width:540,
    submit:async values=>{
      const added=await api('folders/configured',{
        label:String(values.label||'').trim(),
        path:String(values.path||'').trim(),
        allowSave:Boolean(values.allowSave),
      })
      await refresh(true)
      delete s.filters.configuredFolders
      await loadConfiguredFolders(true)
      toast('Added '+added.folder.label)
    },
  })
  const picker=form.querySelector('[data-pick-folder]')
  if(picker){
    picker.onclick=async()=>{
      const picked=await pickFolder('Choose a folder for Mercury')
      if(!picked||picked===unavailable)return
      form.elements.path.value=picked
      if(!form.elements.label.value.trim()){
        const base=picked.replace(/[\\/]+$/,'').split(/[\\/]/).pop()||''
        form.elements.label.value=base.replace(/[^\w .()-]+/g,' ').trim().slice(0,63)
      }
    }
  }
})

on('folder-toggle-save',async value=>{
  const [label,flag]=value.split('|')
  const allowSave=flag==='1'
  await apiPatch('folders/configured/'+encodeURIComponent(label),{allowSave})
  await refresh(true)
  delete s.filters.configuredFolders
  await loadConfiguredFolders(true)
  toast(allowSave?'Reviewed file saves enabled for '+label:'Reviewed file saves turned off for '+label)
})

on('folder-config-remove',label=>{
  confirmAction(
    'Remove '+label+' from this computer?',
    'Mercury stops syncing new changes from this folder. Original files on disk and existing Brain copies are not deleted.',
    'Remove folder',
    async()=>{
      await apiDelete('folders/configured/'+encodeURIComponent(label))
      await refresh(true)
      delete s.filters.configuredFolders
      await loadConfiguredFolders(true)
      toast('Removed '+label)
    },
    true,
  )
})

on('folder-connect',()=>{
  const locations=available()
  dialog('Connect a folder',`<p class="dialog-hint">Choose a directory enabled for this local session. Review the files before connecting. Checked folders include future additions. Originals are never changed by syncing.</p>
    <p class="dialog-hint">Only you can use these copies. New or changed text waits for review.</p>
    ${locations.map(label=>line('Folder',label,'Choose files','folder-preview',label,icon('ChevronRight'))).join('')}`,{form:false,width:510})
})
export function folderView(){
  const plan=get(s.sub)
  const back=button(icon('ChevronLeft',14)+'Folders on this computer','go','brain/folders','quiet')
  if(plan?.kind!=='folder')return `<div class="brain-upkeep source-catalog">${back}<p>This folder is unavailable.</p></div>`
  const files=Object.entries(plan.manifest)
  const schedule=get(plan.schedule)
  const last=get(plan.lastRun)
  const saved=(plan.saved||[]).map(r=>get(r.job)).filter(Boolean).reverse()
  const enabled=online(plan)
  const entries=files.map(([path,{source,knowledge,artifact}])=>{
    const item=get(knowledge),src=get(source)
    if(!item||!src)return ''
    return `<div class="line">
      ${line('FileText',path,(src.enabled?item.state:'Disabled')+' · '+time(item.updated),'knowledge',knowledge)}
      ${ib('BookOpen','Source for '+path,'source',source)}
      ${ib('File','Preview '+path,'preview',artifact)}
      ${ib('Trash2','Delete '+path+' from Brain','folder-forget',source)}</div>`
  }).join('')
  return `<div class="brain-upkeep source-catalog folder-hub">
    ${back}
    <div class="line">${summary(plan.name,'Only you · Check changes every minute')}
      ${ib('Ellipsis','Folder menu','folder-menu',plan.id,'',19)}</div>
    <div class="card stack">
      <div class="line"><span class="flex" role="status">${icon(plan.paused?'Pause':'Folder',17)}${h(state(plan))}</span>
        ${enabled?button(plan.paused?'Resume':'Sync now','folder-control',plan.id+'|'+(plan.paused?'resume':'sync'),'btn',disabled(plan.status==='Syncing')):''}
      </div>
      <small>${time(plan.checked)} · ${files.length} files · ${plan.changes} changed</small>
      ${!enabled?'<p class="dialog-hint">This folder is unavailable on this server. Start the app with the original folder enabled. Existing copies stay in the Brain.</p>':
        plan.issue?`<p class="danger">${h(plan.issue)}</p>`:''}
      ${skipped(plan)}
      <div class="line wrap">
        <div class="fill"><b>On file changes</b>
          <small>${schedule?'Run '+h(schedule.name):plan.schedule?'Schedule unavailable':'No automatic runs'}</small>
          ${plan.triggerStatus?`<small>${h(plan.triggerStatus)}</small>`:''}
        </div>
        ${last?button('Last run','job',last.id,'quiet'):''}
        ${enabled||plan.schedule?button(schedule?'Manage':'Choose schedule','folder-trigger',plan.id,'btn'):''}
      </div>
    </div>
    ${saved.length?`<h3>Saved from chat</h3>${saved.map(j=>
      line('ReceiptText',j.fileResult.name,time(j.fileResult.at)+' · '+j.agentName,'receipt',j.id,icon('ChevronRight'))).join('')}`:''}
    <div class="line wrap"><h3>Synced files</h3>
      ${enabled?button('Choose files…','folder-choose',plan.id,'quiet'):''}</div>
    ${entries||'<p class="upkeep-empty">Files appear here after the next successful sync.</p>'}
  </div>`
}
on('folder-menu',(key,anchor)=>{
  const f=get(key)
  if(!f)return
  const action=(glyph,text,mode,off=false)=>row(glyph,text,'folder-control',key+'|'+mode,'',disabled(off))
  const contents=[
    action('RefreshCw','Sync now','sync',f.paused||!online(f)||f.status==='Syncing'),
    row('Files','Choose files…','folder-choose',key,'',disabled(!online(f))),
    row('Repeat2','On file changes…','folder-trigger',key,'',disabled(!online(f)&&!f.schedule)),
    f.paused?action('Play','Resume','resume',!online(f)):action('Pause','Pause','pause'),
    row('Link2Off','Disconnect','folder-disconnect',key)
  ]
  menu(anchor,contents.join(''),{label:'Folder menu',width:214})
})
on('folder-control',async value=>{
  const [key,mode]=value.split('|'),plan=get(key)
  if(!plan)throw new ValidationError('This folder is unavailable.')
  await action('folder.control',{...rev(plan),mode})
})
on('folder-disconnect',key=>{
  const plan=get(key)
  confirmAction('Disconnect '+plan.name+'?','Stop syncing and automatic runs from this folder. Keep the private copies already in your Brain.','Disconnect',async()=>{
    await action('folder.control',{...rev(plan),mode:'disconnect'})
    navigate('brain/folders')
  })
})
on('folder-forget',id=>{
  const source=get(id)
  confirmAction('Delete from Brain?','Stop syncing this file and remove its knowledge. The original and current Artifacts copy will remain.','Delete from Brain',()=>action('source.delete',rev(source)),true)
})
on('folder-trigger',key=>{
  const plan=get(key)
  const items=all('schedule').filter(i=>online(plan)&&mine(i)&&i.enabled&&!i.room&&i.scope==='private')
  const current=items.find(i=>i.id===plan.schedule)
  const form=dialog('On file changes',`<p class="dialog-hint">Run a schedule after a change in ${h(plan.name)}, at most once a minute. The first scan won’t start it. File names and contents stay out of this trigger.</p>
    ${select('choice','Choose an active schedule',[['',plan.schedule?'Turn off automatic runs':'Select a schedule'],...items.map(i=>[i.id,i.name])],current?.id||'')}
    <div class="schedule-choice"></div>
    <p class="dialog-hint">Only personal, private schedules are available. A run uses its normal model, permission settings and approvals. Runs can use credits.</p>
    ${footer('Enable automatic runs')}`,{width:510,submit:async values=>{
      const item=items.find(i=>i.id===values.choice)
      await action('folder.trigger',{...rev(plan),schedule:item?.id||'',scheduleVersion:item?.version||0})
      toast(item?'Automatic runs enabled':'Automatic runs off')
    }})
  form.dataset.plan=key
  const choice=form.elements.choice,submit=form.querySelector('[type=submit]')
  choice.onchange=()=>{
    const selected=items.find(i=>i.id===choice.value)
    const detail=form.querySelector('.schedule-choice')
    detail.textContent=selected?selected.prompt:items.length?'':'Create or resume a private schedule first.'
    detail.hidden=!detail.textContent
    submit.disabled=!plan.schedule&&!selected
    submit.textContent=selected?'Enable automatic runs':plan.schedule?'Turn off automatic runs':'Enable automatic runs'
  }
  choice.onchange()
})
