// A company's Mercury, from this Mac: connect with a short code, open its own window, disconnect.
// Nothing of the two is mixed: the company's work stays in that window.
import {can,companyForget,companyWindow} from '../native.ts'
import {api} from './api.js'
import {s,afterDraw,draw} from './state.js'
import './in-step.js'
import {button,confirmAction,dialog,field,footer,guard,h,on,row,toast} from './ui.js'
import {block,setting} from './settings-ui.js'
import {copyRows} from './company-copies.js'

let known=null,copies=[],problem=''

async function list() {
  if(!can('companies'))return []
  try{
    const answer=await api('company')
    known=answer.companies
    copies=answer.copies||[]
    problem=''
  }catch(error){
    known=[]
    problem=error.message
  }
  return known
}

/** The rows of the workspace switcher below the workspaces of this Mac. */
export async function companyRows() {
  if(!can('companies'))return ''
  const companies=await list()
  return `<hr>${companies.length?'<small>Companies</small>':''}${companies.map(c=>row('Building2',c.name,'open-company',c.id)).join('')}
    ${row('Plus','Connect to a company','connect-company')}`
}

/** Checks the connection, then opens its window. A connection the server ended leaves nothing behind. */
async function openCompany(id) {
  try{
    await api('company/'+encodeURIComponent(id)+'/open',{})
    await companyWindow(id)
  }catch(error){
    const companies=await list()
    if(!problem&&!companies.some(c=>c.id===id))await companyForget(id)
    draw()
    throw error
  }
}

function connect() {
  dialog('Connect to a company',`<p class="dialog-hint">On the company’s page, signed in, open Settings, Devices and get a code.</p>
    ${field('address','Address','','required maxlength="200" placeholder="mercury.example.com" autocapitalize="off" spellcheck="false" autofocus')}
    ${field('code','Code','','required maxlength="20" autocomplete="off" autocapitalize="characters" spellcheck="false"')}
    ${field('device','Name of this Mac','My Mac','maxlength="80"')}
    ${footer('Connect')}`,{
    submit:async asked=>{
      const {company,replaced}=await api('company/connect',asked)
      if(replaced)await companyForget(replaced)
      await list()
      draw()
      window.dispatchEvent(new Event('mercury:companies'))
      toast('Connected to '+company.name)
      // Opened after the dialog is gone, so that what goes wrong then is seen.
      guard(openCompany)(company.id)
    }
  })
}

on('open-company',id=>openCompany(id))
on('connect-company',connect)
// The pages drawn by the other section ask with this.
window.addEventListener('mercury:connect-company',guard(()=>{ if(can('companies'))connect() }))

// Settings, Workspace.
const here=()=>s.ws&&s.page==='settings'&&s.id==='workspace'&&can('companies')
let seen=false
afterDraw(guard(async()=>{
  const now=!!here()&&!seen
  seen=!!here()
  if(!now)return
  await list()
  draw()
}))

// A copy of a company's backups was switched on, off or run.
window.addEventListener('mercury:companies',guard(async()=>{
  await list()
  draw()
}))

export function companySettings() {
  if(!can('companies'))return ''
  const rows=(known||[]).map(c=>setting(c.name,'Signed in as '+c.person,
    `<div class="flex">${button('Open','open-company',c.id,'btn',`aria-label="Open ${h(c.name)}"`)}
    ${button('Notes in step…','in-step',c.id,'quiet',`aria-label="Notes in step with ${h(c.name)}"`)}
    ${button('Disconnect','disconnect-company',c.id,'quiet',`aria-label="Disconnect ${h(c.name)}"`)}</div>`)).join('')
  return block('Companies',rows+copyRows(known||[],copies)+setting('Connect to a company',
    'Its Mercury opens in a window of its own. What is on this Mac stays on this Mac.',button('Connect…','connect-company','','btn'))+
    (problem?`<p role="alert" class="danger">${h(problem)}</p>`:''))
}

on('disconnect-company',async id=>{
  const company=known?.find(c=>c.id===id)
  if(!company)return
  // The folders kept in step end with the connection, so the question names them.
  const kept=await api('company/'+encodeURIComponent(id)+'/step').then(step=>step.folders.map(f=>f.folder),()=>[])
  confirmAction('Disconnect '+company.name+'?',
    'This Mac is signed out, and its key and everything that window stored are removed. Your work stays on the company’s server. '+
    'Backups already copied stay in their folder, and no more are copied.'+
    (kept.length?' No longer kept in step: '+kept.join(', ')+'.':''),
    'Disconnect',async()=>{
      const {told}=await api('company/'+encodeURIComponent(id)+'/disconnect',{})
      await companyForget(id)
      await list()
      draw()
      window.dispatchEvent(new Event('mercury:companies'))
      toast(told?'Disconnected from '+company.name:
        'Removed from this Mac. '+company.name+' could not be told: sign this Mac out there, under Settings, Devices.',!told)
    },true)
})
