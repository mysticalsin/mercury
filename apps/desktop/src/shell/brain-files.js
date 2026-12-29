// The Brain as files in the person's own folder: the switch, what it says about itself, and in To
// review the files that were taken away and the words that differ. Only on the person's own computer.
import {all,get,action} from './state.js'
import {on,h,button,dialog,footer,toast,date,rev,confirmAction} from './ui.js'
import {setting,block} from './settings-ui.js'
import {offered} from '../place.ts'

const LABEL='Also keep the Brain as files in your folder'
const WHAT='Approved knowledge for everybody and what is for you alone is written as Markdown, with a copy of each uploaded original. Nothing that is only for an agent or a room, nothing waiting in To review, and nothing from a locked note.'
const SYNC='A folder kept by iCloud, OneDrive or Dropbox is copied by that service.'

const state=()=>offered('folders')?all('brainFiles')[0]:undefined
export const goneFiles=()=>state()?.on?state().gone||[]:[]

const where=f=>`${f.folder} and ${f.sources}, in your notes folder`

function words(f){
  if(!f.on)return `${WHAT} It goes into a Brain folder and a Sources folder in your notes folder, under other names if you already have those. ${SYNC}`
  return [`Written to ${where(f)}. Edits you make there come back as a new version. ${SYNC}`,
    f.rebuilt?`${f.rebuilt} ${f.rebuilt===1?'thing was':'things were'} filled in from these files. Chats, reviews and who read what are not in the files, so they did not come back.`:'',
    f.problem?`Not everything is written: ${f.problem} Mercury tries again.`:'',
    f.unmatched?.length?`No workspace here has the name of these folders, so they are left alone: ${f.unmatched.join(', ')}.`:'',
    ...(f.unread||[]).slice(0,3).map(file=>`${file.path} was not read. ${file.why}`),
  ].filter(Boolean).join(' ')
}

export function brainFilesRow(){
  const f=state()
  if(!f)return ''
  const control=button('<i></i>','brain-files-switch','','switch',`role="switch" data-focus="brain-files" aria-label="${LABEL}" aria-checked="${f.on}"`)
  return setting(LABEL,words(f),control,'brain-files','FileText')
}
export const brainFilesBlock=()=>state()?block('',brainFilesRow()):''

on('brain-files-switch',()=>{
  const f=state()
  if(!f)return
  if(!f.on){
    confirmAction(LABEL+'?',`${WHAT} It is written into your notes folder now and kept up to date. ${SYNC}`,'Write the files',async()=>{
      await action('brainfiles.switch',{on:true})
      toast('The Brain is kept as files too')
    })
    return
  }
  dialog('Stop keeping the Brain as files',
    `<p class="dialog-hint">The Brain itself stays. What should happen to the files in ${h(where(f))}?</p>
    <label class="check"><input type="radio" name="files" value="keep" checked> Keep them as they are. Mercury no longer changes them.</label>
    <label class="check"><input type="radio" name="files" value="trash"> Move them to Mercury’s trash</label>
    ${footer('Switch off')}`,
    {submit:async values=>{
      await action('brainfiles.switch',{on:false,trash:values.files==='trash'})
      toast(values.files==='trash'?'The files are in the trash':'The files stay as they are')
    }})
})

export function goneSection(){
  const gone=goneFiles()
  if(!gone.length)return ''
  const line=file=>`<li><div class="said"><span><b>${h(file.title)}</b> The file ${h(file.path)} is gone. Nothing was removed from the Brain.</span><div class="flex wrap">
    ${button('Write it again','brain-files-write',file.id,'btn',`aria-label="Write it again: ${h(file.title)}"`)}
    ${button('Remove from the Brain','brain-files-remove',file.id,'quiet',`aria-label="Remove from the Brain: ${h(file.title)}"`)}</div></div></li>`
  return `<section class="brain-slot"><h3>Files that are gone</h3><ul class="day-lines">${gone.map(line).join('')}</ul></section>`
}
on('brain-files-write',async id=>{
  await action('brainfiles.write',{id})
  toast('Written again')
})
on('brain-files-remove',id=>{
  const item=get(id)
  if(!item)return
  confirmAction('Remove from the Brain?',`“${item.title}” is removed from the Brain.`,'Remove',async()=>{
    await action('brain.delete',rev(item))
  },true)
})

/** The card for words of a file that could not simply be taken over, or nothing for any other item. */
export function rivalCard(waiting){
  const item=waiting.rivalOf&&get(waiting.rivalOf)
  if(!item||!offered('folders'))return ''
  const side=(label,k)=>`<div class="stack"><small>${label} · ${date(k.updated)}</small><b>${h(k.title)}</b><p>${h(k.text.slice(0,2000))}${k.text.length>2000?'…':''}</p></div>`
  return `<article class="review-card card stack">
    <p>This was changed in its file and in Mercury, or by someone who may not change it. Both are kept. Which should it say?</p>
    ${side('In the Brain now',item)}${side('In the file',waiting)}
    <div class="flex wrap end review-actions">
      ${button('Keep the Brain’s words','brain-files-choose',waiting.id+'|brain','quiet')}
      ${button('Keep the file’s words','brain-files-choose',waiting.id+'|file','primary')}
    </div></article>`
}
on('brain-files-choose',async key=>{
  const [id,keep]=key.split('|')
  await action('brainfiles.choose',{id,keep})
  toast('Done')
})
