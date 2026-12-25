// What the person at this computer lets agents reach, apart from uploads. The local server checks
// and keeps the choice; it takes effect when Mercury starts again.
import {can,pickFolder} from '../native.ts'
import {api} from './api.js'
import {s,afterDraw,draw} from './state.js'
import {$,on,h,button,dialog,field,area,checkbox,footer,toast} from './ui.js'
import {setting,open} from './settings-ui.js'
import {offered} from '../place.ts'

const RESTART='Quit and reopen Mercury to use the change.'

afterDraw(()=>{
  if(s.page!=='settings'||s.id!=='devices')delete s.filters.computer
  else if(offered('folders')&&!s.filters.computer){
    const result=s.filters.computer={}
    api('computer').then(data=>result.data=data,error=>result.error=error.message)
      .then(()=>{if(s.filters.computer===result)draw()})
  }
})

export function computerFolders(){
  const {data,error}=s.filters.computer||{}
  const names=Object.keys(data?.folders||{})
  const summary=error||(!data?'Loading…':!names.length&&!data.toolUrls.length?'None chosen.':
    `${names.length} ${names.length===1?'folder':'folders'} and ${data.toolUrls.length} local tool ${data.toolUrls.length===1?'address':'addresses'} chosen.`+
    (data.restartNeeded?' '+RESTART:''))
  return setting('Folders and local tools agents may use',summary,data?open('Choose','computer-choose'):'','','FolderPlus')
}

on('computer-choose',()=>{
  const data=s.filters.computer?.data
  if(!data)return
  const rows=Object.entries(data.folders).map(([name,path])=>
    `<fieldset><legend>${h(name)}</legend><p>${h(path)}</p>
    ${checkbox('save:'+name,'Agents may propose new files here',data.saveFolders.includes(name))}
    ${checkbox('remove:'+name,'Remove this folder',false)}</fieldset>`).join('')
  const picker=can('pickFolder')?button('Choose…','computer-pick','','btn'):''
  dialog('Folders and local tools',
    `${rows}<fieldset><legend>Add a folder</legend>${field('name','Name','','maxlength="63"')}
    ${field('folder','Folder path','','spellcheck="false"')}${picker}</fieldset>
    ${area('tools','Local tool addresses, one per line',data.toolUrls.join('\n'),'spellcheck="false" placeholder="http://127.0.0.1:8765/mcp"')}
    <p>A change to folders counts after you quit and reopen Mercury. A new tool address works at once.</p>${footer('Save')}`,
    {submit:async values=>{
      const folders={},saveFolders=[]
      for(const [name,path] of Object.entries(data.folders)){
        if(values['remove:'+name])continue
        folders[name]=path
        if(values['save:'+name])saveFolders.push(name)
      }
      const path=values.folder.trim()
      if(path){
        const name=values.name.trim()||path.split(/[\\/]/).filter(Boolean).pop()||''
        if(name in folders)throw new Error('Give each folder its own name.')
        folders[name]=path
      }
      const toolUrls=values.tools.split('\n').map(url=>url.trim()).filter(Boolean)
      const saved=await api('computer',{folders,saveFolders,toolUrls})
      if(s.filters.computer)s.filters.computer.data=saved
      draw()
      toast(saved.restartNeeded?'Saved. '+RESTART:'Saved.')
    }})
})

on('computer-pick',async()=>{
  const path=await pickFolder('Choose a folder for your agents')
  const input=$('#dialog [name="folder"]')
  if(path&&input)input.value=path
})
