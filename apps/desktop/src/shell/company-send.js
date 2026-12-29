// "Send to <company>": the exact text is shown, lines can be cut, and only what is shown is sent.
// Also what left this Mac, and moving a whole workspace to the company's server.
import {can} from '../native.ts'
import {onServer} from '../place.ts'
import {api} from './api.js'
import {s,afterDraw,draw} from './state.js'
import {button,confirmAction,dialog,footer,guard,h,on,select,toast} from './ui.js'
import {block,setting} from './settings-ui.js'

const at=id=>'company/'+encodeURIComponent(id)
/** The companies this Mac is connected to. None where this window cannot reach one. */
async function companies() {
  if(!can('companies')||onServer())return []
  return (await api('company')).companies
}

const MARK={name:'Name',amount:'Amount',address:'Address'}
const words=line=>line.segments.map(part=>part.what?`<mark title="${MARK[part.what]}">${h(part.text)}</mark>`:h(part.text)).join('')
function lineRow(line,off,whole) {
  if(line.cut)return `<p class="send-line"><s>${words(line)}</s> <small>Cut: ${h(line.cut)}</small></p>`
  if(whole)return `<p class="send-line">${words(line)}</p>`
  const why=line.why?` <small>${h(line.why)}, so it starts unticked.</small>`:''
  return `<label class="send-line check"><input type="checkbox" data-line="${line.n}" ${off.has(line.n)?'':'checked'}> <span>${words(line)||'&nbsp;'}${why}</span></label>`
}

/** `asked` is `{kind,id,workspace}`, and for a new version also where it went before. */
export async function send(asked) {
  const known=await companies()
  if(!known.length){
    window.dispatchEvent(new Event('mercury:connect-company'))
    return
  }
  let company=known.find(c=>c.id===asked.company)||known[0]
  let parts=asked.parts||null, preview
  let places, place=asked.place, share=asked.share||'workspace', anyway=false
  const off=new Set()
  const item={kind:asked.kind,id:asked.id,workspace:asked.workspace||''}
  // Lines left out the last time start unticked.
  const look=async()=>{
    preview=await api('company/preview',{...item,parts})
    // What is sent is what was looked at, also when the parts are those of last time.
    if(preview.parts.length)parts=preview.parts.filter(p=>p.on).map(p=>p.key)
    for(const line of preview.lines)if(line.left)off.add(line.n)
  }
  // Sent before: it starts with the place and the audience of last time.
  const before=()=>preview.before||[]
  const lastTime=()=>{
    const last=before().find(b=>b.address===company.address)
    if(last){place=last.place;share=last.share}
  }
  const already=()=>before().map(b=>{
    const name=known.find(c=>c.address===b.address)?.name||b.address
    return `<p class="dialog-hint">Sent already to ${h(b.placeName||'a workspace')} at ${h(name)}, ${b.share==='private'?'only you':'everyone there'}.</p>`
  }).join('')

  const show=()=>{
    if(!places.some(p=>p.id===place))place=places[0]?.id
    const role=places.find(p=>p.id===place)?.role
    const whole=preview.whole
    dialog('Send to '+company.name,`
      ${known.length>1?select('company','Company',known.map(c=>[c.id,c.name]),company.id):''}
      ${places.length?select('place','Workspace there',places.map(p=>[p.id,p.name]),place):
        '<p class="danger">You have no workspace there yet.</p>'}
      ${select('share','Who sees it there',[['workspace','Everyone in that workspace'],['private','Only you']],share)}
      ${share==='workspace'&&role==='member'&&(item.kind==='note'||item.kind==='meeting'||item.kind==='brain')?
        '<p class="dialog-hint">An admin there says yes before everyone sees it.</p>':''}
      ${preview.parts.length?`<fieldset><legend>Parts of the meeting</legend>${preview.parts.map(p=>
        `<label class="check"><input type="checkbox" data-part="${h(p.key)}" ${p.on?'checked':''}> ${h(p.label)}</label>`).join('')}</fieldset>`:''}
      ${already()}
      ${preview.locked?`<p class="danger">An agent wrote this from a note that is locked now.</p>
        <label class="check"><input type="checkbox" name="anyway" required ${anyway?'checked':''}> Send it all the same</label>`:''}
      <p class="dialog-hint">${whole?'The whole file goes, exactly as it is on this Mac. The text below is what Mercury could read in it.':
        'This is exactly what leaves this Mac. Untick a line to leave it out.'}</p>
      ${preview.keys.length?'<p class="dialog-hint">Keys that Mercury knows by their form were cut.</p>':''}
      ${preview.notes.map(note=>`<p class="dialog-hint">${h(note)}</p>`).join('')}
      <p><strong>${h(preview.title)}</strong></p>
      ${whole?`<p>The file ${h(whole.name)} goes whole, ${Math.ceil(whole.size/1000)} KB.</p>`:''}
      <div class="send-text" role="group" aria-label="What is sent">${preview.lines.map(line=>lineRow(line,off,whole)).join('')}</div>
      ${footer('Send','Cancel',places.length?'':'disabled')}`,{
      width:620,
      init:box=>{
        box.onchange=guard(async event=>{
          const el=event.target
          if(el.dataset.line){
            const n=Number(el.dataset.line)
            el.checked?off.delete(n):off.add(n)
            return
          }
          if(el.name==='anyway'){
            anyway=el.checked
            return
          }
          if(el.name==='share')share=el.value
          if(el.name==='place')place=el.value
          if(el.name==='company'){
            company=known.find(c=>c.id===el.value)
            places=(await api(at(company.id)+'/places')).places
            lastTime()
          }
          if(el.dataset.part){
            parts=[...box.querySelectorAll('[data-part]')].filter(p=>p.checked).map(p=>p.dataset.part)
            off.clear()
            await look()
          }
          show()
        })
      },
      submit:async()=>{
        const sent=await api(at(company.id)+'/send',{...item,parts,cut:[...off],digest:preview.digest,
          place,place_name:places.find(p=>p.id===place)?.name||'',share,...(preview.locked?{anyway}:{})})
        toast(sent.outcome==='same'?'It is there already, unchanged':
          sent.outcome==='both'?'Sent. It was changed there too, so both are kept':
          sent.waits?'Sent. An admin there says yes before everyone sees it':'Sent to '+company.name)
        await load()
        draw()
      }
    })
  }
  await look()
  if(!asked.place){
    company=known.find(c=>c.address===before()[0]?.address)||company
    lastTime()
  }
  places=(await api(at(company.id)+'/places')).places
  show()
}
window.addEventListener('mercury:send-to-company',guard(event=>send(event.detail)))
on('send-to-company',key=>{
  const [kind,id]=key.split('|')
  return send({kind,id,workspace:s.ws.id})
})

/** The button beside a Brain item or a file. Nothing where no company can be reached. */
export function sendButton(kind,id,cls='btn') {
  if(!can('companies')||onServer()||!names.length)return ''
  return button(h(names.length===1?'Send to '+names[0].name:'Send to a company'),'send-to-company',kind+'|'+id,cls)
}

let names=[],sent=[],moved=[]
async function load() {
  names=await companies()
  if(!can('companies')||onServer())return
  sent=(await api('company/sent')).items
  moved=(await api('company/moved')).moved
}
const onSettings=()=>s.ws&&s.page==='settings'&&s.id==='workspace'&&can('companies')&&!onServer()
let first=true,seen=false
afterDraw(guard(async()=>{
  const now=!!onSettings()&&!seen
  seen=!!onSettings()
  if(!now&&!(first&&s.ws&&can('companies')))return
  first=false
  await load()
  if(now||moved.length)draw()
}))
// Drawn again only when something changed: another draw would replace a button that is being pressed.
const known=()=>JSON.stringify([sent,moved])
window.addEventListener('mercury:companies',guard(async()=>{
  const before=known()
  await load()
  if(known()!==before)draw()
}))

/** Where a workspace of this Mac was moved to, if it was. */
export const movedAway=wid=>moved.find(m=>m.workspace===wid)
/** Said above a moved workspace, and where its message box would be. */
export function movedNote() {
  const away=s.ws&&movedAway(s.ws.id)
  if(!away)return ''
  const company=names.find(c=>c.name===away.name_of_company)
  return `<div class="chat-notice" role="status">Moved to ${h(away.name_of_company)}, read only here. ${
    company?button('Open it there','open-company',company.id,'link'):''}</div>`
}

const KIND={note:'Note',meeting:'Meeting',brain:'Brain item',file:'File'}
function sentRow(item) {
  const key=item.from+'|'+item.place
  const state=item.gone?'':item.changed?' Changed here since.':''
  return setting(item.title,`${KIND[item.kind]} sent to ${item.placeName||'a workspace'} at ${item.name}.${state}`,
    `<div class="flex">${item.changed&&item.company?button('Send the new version','send-again',key,'btn'):''}
    ${item.company?button('Take back','take-back',key,'quiet',`aria-label="Take back ${h(item.title)}"`):''}</div>`)
}

/** Settings, Workspace: what left this Mac, and where this workspace lives. */
export function sendingSettings() {
  if(!can('companies')||onServer())return ''
  const here=moved.find(m=>m.workspace===s.ws.id)
  const move=here?setting('This workspace moved to '+here.name_of_company,
      'Here it can only be read, and nothing was removed. Its schedules are paused on this Mac.',button('Change it here again','move-back',here.workspace,'btn')):
    names.map(c=>setting('Move this workspace to '+c.name,'You see what goes along and what stays before anything is copied.',
      button('Move…','move-workspace',c.id,'btn',`aria-label="Move to ${h(c.name)}"`))).join('')
  return (sent.length?block('Sent from this Mac',sent.map(sentRow).join('')):'')+(move?block('Where this workspace lives',move):'')
}

const find=key=>sent.find(item=>item.from+'|'+item.place===key)
on('send-again',key=>{
  const item=find(key)
  if(item)return send(item)
})
on('take-back',key=>{
  const item=find(key)
  if(!item)return
  confirmAction('Take it back from '+item.name+'?',
    'It is removed from that server, with earlier versions kept there, also ones that were edited there. What Mercury cannot reach: copies people made of it, files they downloaded or exported, the server’s backups, and answers that already quoted it.',
    'Take back',async()=>{
      const {removed}=await api(at(item.company)+'/take-back',{from:item.from,place:item.place})
      await load()
      draw()
      toast(removed?'Removed from '+item.name:'There was nothing left of it at '+item.name)
    },true)
})

const list=rows=>`<ul>${rows.map(row=>`<li>${h(row)}</li>`).join('')}</ul>`
on('move-workspace',async id=>{
  const wid=s.ws.id
  const plan=await api(at(id)+'/move/'+encodeURIComponent(wid))
  dialog('Move '+plan.name+' to '+plan.company,`
    <h3>Goes along</h3>${list(plan.goes.map(([what,count])=>what+': '+count))}
    <h3>Stays on this Mac</h3>${list(plan.stays)}
    <p class="dialog-hint">Schedules arrive paused. Private things stay yours. Once the server has counted everything,
      the workspace here can only be read. Nothing is removed from this Mac: you can use it here again at any time.</p>
    ${footer('Copy and move')}`,{
    width:520,
    submit:async()=>{
      const {counts}=await api(at(id)+'/move/'+encodeURIComponent(wid),{})
      await load()
      draw()
      toast(`Moved. The server has all ${counts.records} records and ${counts.files} files.`)
    }
  })
})
on('move-back',wid=>confirmAction('Change it here again?',
  'What moved stays on the server, and the two are not kept in step. Schedules that were running here run again.',
  'Change it here',async()=>{
    await api('company/moved/'+encodeURIComponent(wid)+'/back',{})
    await load()
    draw()
  }))
