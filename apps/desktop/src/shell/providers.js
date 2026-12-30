import {s,draw} from './state.js'
import {api} from './api.js'
import {findModels,lookOnce} from './models.js'
import {limitLines} from './model-card.js'
import {modelOffer} from './model-offer.js'
import {$,h,button,on,dialog,footer,toast,guard,confirmAction} from './ui.js'
import {icon} from './icons.js'
import {block,setting,open,muted} from './settings-ui.js'
import {heldBy,here,offered,onServer,runsTheCompany} from '../place.ts'
import {companyLimits} from './server-limits.js'

// What the server last said. Asked once per visit to the workspace, and again after a change or
// Check again, because asking about a program starts it.
let setup=null,programs=null,privacy=null,asked=false,failed=''
export async function load(){
  asked=true
  failed=''
  const got=async(path,keep)=>{
    try{keep(await api(path))}catch(error){failed=error.message}
    draw()
  }
  // Only says who may move the switch, so a refusal here is no error of the page.
  api('privacy').then(v=>{privacy=v;draw()}).catch(()=>{})
  await Promise.all([got('model-setup',v=>setup=v),offered('localModels')&&got('model-setup/programs',v=>programs=v.programs)])
}
window.addEventListener('workspace-changing',()=>{setup=programs=privacy=null;asked=false})
// A key can be refused in a chat, so the saved rows are read again. This starts no program.
const reread=()=>api('model-setup').then(found=>{setup=found;draw()}).catch(()=>{})
window.addEventListener('hashchange',()=>{if(asked&&location.hash==='#settings/plans')reread()})
document.addEventListener('job-state',event=>{if(asked&&event.detail.blocked?.why==='key')reread()})

const STATES={ready:'Ready',signed_out:'Signed out',not_installed:'Not installed',needs_update:'Needs an update',off:'Off',failed:'Not working'}
const KEPT='Leave blank to keep the saved key'
const symbol=glyph=>`<span class="symbol">${icon(glyph,16)}</span>`
const line=text=>`<p>${h(text)}</p>`

function programRow(row){
  const about=[row.version?'Version '+row.version:'',row.path||''].filter(Boolean).join(' · ')
  const lines=row.added?[...new Set((s.session.capabilities.models||[]).filter(m=>m.startsWith(row.name+' · ')).flatMap(limitLines))]:[]
  return `<section class="setting-row plan-row" aria-label="${h(row.name)}">${symbol('SquareTerminal')}<div class="fill">
    <h4>${h(row.name)}</h4>
    <p><strong>${h(STATES[row.state])}</strong>${row.added?' · In use':''}</p>
    ${about?line(about):''}${row.detail?line(row.detail):''}
    ${row.state==='not_installed'?line('Install it from its maker, then check again.'):
      line('It uses its own sign-in, which Mercury never sees. What it is asked goes to its maker.')}
    ${row.state==='signed_out'?`<p>Type this in Terminal, then check again.</p><div class="flex"><code>${h(row.signIn)}</code>${button('Copy','copy-command',row.signIn,'quiet')}</div>`:''}
    ${lines.map(line).join('')}</div>
    <div class="flex">${row.added?button('Stop using','model-remove',row.added,'quiet'):
      row.state==='ready'?button('Use in Mercury','use-program',row.kind,'btn'):''}</div></section>`
}
function keyState(saved){
  if(saved.refused)return 'Key not accepted'
  return 'Saved'+(saved.tail?' · ends in '+saved.tail:'')
}
function keyRow(name,kind,saved,note){
  return `<section class="setting-row key-row" aria-label="${h(name)}"><div class="fill"><h4>${h(name)}</h4>
    <p data-key-state>${h(saved?(saved.id===worked&&!saved.refused?'Working · ':'')+keyState(saved):note)}</p></div>
    <div class="flex">${saved?button('Test','model-test',saved.id,'quiet')+button('Replace','add-key',kind+'|'+saved.id,'quiet')+button('Remove','key-remove',saved.id,'quiet'):
      button(kind==='custom'?'Add a server':'Add key','add-key',kind+'|','btn')}</div></section>`
}
// The key that was just checked or tested and did answer.
let worked=''

function onDevice(){
  if(!setup)return ''
  const on=setup.onDeviceOnly
  const held=heldBy(privacy)
  const may=privacy&&!held&&runsTheCompany()
  return block('',setting('On-device only',held?'Nothing is sent to another computer. '+held:on?
      'Nothing is sent to another computer by itself. Programs and keys that send there are not used. Reading a web page or downloading a model asks you first.':
      'Off. Models, agents and online apps may send to other computers.',
    may?button('<i></i>','on-device','','switch',`role="switch" data-focus="switch-on-device" aria-label="On-device only" aria-checked="${on}"`):
      muted(on?'On':'Off')))
}
on('on-device',async()=>{
  await api('privacy',{modelMode:setup.onDeviceOnly?'cloud_enabled':'on_device_only'})
  window.dispatchEvent(new Event('mercury-privacy-chosen'))
  privacy=null
  await changed()
})

export function plans(){
  lookOnce()
  if(!asked)load()
  const failure=failed?`<p class="form-error" role="alert">${h(failed)}</p>`:''
  const waiting=text=>`<p class="dialog-hint" role="status">${h(text)}</p>`
  const models=(s.session.capabilities.models||[]).filter(m=>m!=='Local tools')
  return failure+onDevice()+modelOffer()+
    (offered('localModels')?block('Your plans',programs?programs.map(programRow).join(''):waiting('Looking for programs on this Mac…'),
      'their own programs on this Mac',open('Check again','check-programs'),'provider-list'):'')+
    block('Your API keys',setup?setup.keys.map(k=>keyRow(k.name,k.kind,k.saved,'No key saved')).join('')+
      setup.others.map(o=>keyRow(o.name,'custom',o,'')).join('')+
      keyRow('Another server','custom',null,'Any server that works like OpenAI, at an address you enter.'):waiting('Reading your keys…'),
      'your provider bills you')+
    block('Models',setting('Ready to choose',models.length?models.join(', '):offered('localModels')?'No model found. Start Ollama or LM Studio, add a key or use a plan, then check again.':'No model found. Add a key, then check again.',
      open('Check again','check-programs')))+
    block('When a model cannot run',setting('Mercury stops and asks','The chat says what happened and offers to try again or choose another model. It never moves by itself.',muted('Always')))+
    companyLimits()
}

async function changed(){
  await findModels().catch(()=>{})
  await load()
}
on('check-programs',async()=>{
  programs=setup=null
  draw()
  await changed()
})
on('use-program',async kind=>{
  await api('model-setup/program',{kind})
  await changed()
})
on('model-remove',async id=>{
  await api('model-setup/remove',{id})
  worked=''
  await changed()
})
// A key cannot be read back once it is gone, so this one asks first.
on('key-remove',id=>{
  const keyed=setup.keys.find(k=>k.saved?.id===id)
  const {name}=keyed||setup.others.find(o=>o.id===id)
  confirmAction(keyed?`Remove the ${name} key?`:`Remove ${name}?`,
    `Chats and agents set to ${name} models stop working until you ${keyed?'add a key':'add this server'} again.`,'Remove',async()=>{
      await api('model-setup/remove',{id})
      worked=''
      await changed()
    },true)
})
on('model-test',async id=>{
  const result=await api('model-setup/test',{id})
  worked=result.working?id:''
  toast(result.working?'Working':result.detail,!result.working)
  await load()
})

on('add-key',value=>{
  const [kind,id]=value.split('|')
  const custom=kind==='custom'
  const known=custom?setup.others.find(o=>o.id===id):null
  const row=setup.keys.find(k=>k.kind===kind)
  const title=custom?'Another server':(id?'Replace the ':'Add your ')+row.name+' key'
  const form=dialog(title,`<p class="dialog-hint">${custom?'The key is sent only to the address below.':
      'Mercury checks the key by asking '+h(row.name)+' for its list of models. It is kept '+(onServer()?'sealed on this server':'in your keychain')+' and sent only to '+h(row.address)+'.'}</p>
    ${custom?`<label class="field">Address<input name="address" value="${h(known?.endpoint||'')}" spellcheck="false" autofocus></label>
      <label class="field">Name<input name="name" value="${h(known?.name||'')}" maxlength="40" placeholder="Another server"></label>`:''}
    <label class="field">${custom?'API key, if it needs one':'API key'}<input name="key" type="password" autocomplete="off" placeholder="${known?.hasKey?KEPT:''}" ${custom?'':'autofocus'}></label>
    <div data-offline hidden><p class="dialog-hint" role="status"></p>${button('Save without checking','save-unchecked','','btn')}</div>
    ${footer('Save')}`,{submit:(values,box)=>send(box,values,false)})
  const send=async(box,values,unchecked)=>{
    const result=await api('model-setup/key',{kind,id,unchecked,...values})
    if(!result.saved){
      const offline=$('[data-offline]',box)
      $('p',offline).textContent=result.detail
      offline.hidden=false
      return false
    }
    worked=result.checked?result.id:''
    await changed()
  }
  // A saved key stays with its own address, so the field offers to keep it only there.
  if(known?.hasKey)form.elements.address.addEventListener('input',event=>{
    form.elements.key.placeholder=event.target.value.trim().replace(/\/+$/,'')===known.endpoint?KEPT:''
  })
  form.addEventListener('click',guard(async event=>{
    if(!event.target.closest('[data-cmd=save-unchecked]'))return
    if(await send(form,Object.fromEntries(new FormData(form)),true)!==false)$('[data-cmd=dismiss]',form)?.click()
  }))
})
// The dialog handles its own press.
on('save-unchecked',()=>{})
