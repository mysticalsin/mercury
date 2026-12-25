import {s,draw} from './state.js'
import {api,apiDelete} from './api.js'
import {icon} from './icons.js'
import {$,h,button,on,dialog,confirmAction,field,footer,toast} from './ui.js'
import {block,setting,open,muted} from './settings-ui.js'

const localPlan='OpenCode free models, Ollama'
const cliPlans=[
  ['Your Claude plan','Claude Code','claude-code','Sun','Claude plans use Claude Code (`claude auth login`).'],
  ['Your ChatGPT plan','Codex','codex','Sparkles','ChatGPT plans use Codex (`codex login`).'],
  [localPlan,'OpenCode','opencode','SquareTerminal','Use OpenCode or a local Ollama / LM Studio server on this computer.'],
  ['Your Google AI plan','Antigravity CLI','antigravity-cli','Star','Google AI plans use Antigravity CLI (`agy auth login`) or Gemini CLI.'],
  ['Your Grok plan','Grok Build','grok-build','X','Grok plans use Grok Build (`grok auth login`) or an xAI API key.']
]
const keyCatalog=[
  ['openai','OpenAI','https://api.openai.com/v1'],
  ['anthropic','Anthropic','https://api.anthropic.com'],
  ['gemini','Google Gemini','https://generativelanguage.googleapis.com/v1beta'],
  ['openrouter','OpenRouter','https://openrouter.ai/api/v1'],
  ['xai','xAI','https://api.x.ai/v1'],
  ['groq','Groq','https://api.groq.com/openai/v1'],
  ['deepseek','DeepSeek','https://api.deepseek.com'],
  ['mistral','Mistral','https://api.mistral.ai/v1'],
  ['ollama','Ollama','http://127.0.0.1:11434'],
  ['lm-studio','LM Studio','http://127.0.0.1:1234/v1'],
  ['custom','Custom OpenAI-compatible','']
]

const live={loaded:false,loading:false,supported:true,providers:[],installedClis:[],onDeviceOnly:true,usageStatus:'Usage not available yet',recommended:{}}
const symbol=glyph=>`<span class="symbol">${icon(glyph,16)}</span>`
const modelNames=()=>s.session.capabilities.models.slice(1)
const ollamaDescription=()=>modelNames().length?
  modelNames().length+' local model choices configured. Check availability before use.':'No local Ollama models configured'

async function loadLiveProviders(force=false){
  if(live.loading || (live.loaded && !force))return
  live.loading=true
  try{
    const data=await api('models/providers')
    live.providers=data.providers||[]
    live.installedClis=data.installedClis||[]
    live.onDeviceOnly=!!data.onDeviceOnly
    live.usageStatus=data.usageStatus||'Usage not available yet'
    live.recommended=data.recommendedModels||{}
    live.supported=true
    live.loaded=true
    if(s.page==='settings'&&s.id==='plans')draw()
  }catch{
    live.supported=false
    live.loaded=true
  }finally{
    live.loading=false
  }
}

function cliStateText(kind,fallback){
  if(!live.loaded||!live.supported)return fallback
  const found=live.installedClis.includes(kind)
  const configured=live.providers.some(p=>p.kind===kind&&p.enabled)
  const picks=(live.recommended[kind]||[]).join(', ')
  const status=found?(configured?'Installed & enabled on this computer':'Installed on this computer — enable to use'):'Not installed on this computer'
  return `${status}${picks?' · '+picks:''} · ${live.usageStatus}`
}

export function plans(){
  void loadLiveProviders(false)
  const rows=cliPlans.map(([name,cli,kind,glyph,desc])=>{
    const local=name===localPlan
    const subtitle=local&&(!live.loaded||!live.supported)?ollamaDescription():cliStateText(kind,desc)
    return button(`${symbol(glyph)}<div class="fill"><h4>${h(name)}</h4>
      <p>${h(subtitle)}</p></div>
      ${icon('ChevronRight',15)}`,
    'provider',name,'setting-row provider-row'+(local?' local':''),'aria-haspopup="dialog"')
  }).join('')

  const configuredKeys=live.providers.filter(p=>p.needsKey||p.kind==='custom')
  const keyRows=live.supported?(configuredKeys.length?
    configuredKeys.map(p=>setting(p.name,`${p.hasKey?'Encrypted key saved':'No key saved'} · ${p.onDevice?'On-device':'Cloud'}${live.onDeviceOnly&&!p.onDevice?' (blocked by On-device only)':''}`,
      `${open('Edit','provider-key-edit',p.id)}${button('Remove','provider-key-remove',p.id,'quiet')}`)).join(''):
    setting('No API keys connected','Keys are encrypted via macOS Keychain / AES-256-GCM and never shown again after saving.',open('Add API key','provider-key-add'))):
    setting('No API keys connected','Key storage is unavailable on this server.',open('Providers','provider',localPlan))

  return block('Your plans',rows,
    live.usageStatus,open('Check again','check-models'),'provider-list')+
    block('Your API keys',keyRows,'your provider bills you',live.supported&&configuredKeys.length?open('Add API key','provider-key-add'):'')+
    block('On Mercury',setting('Cloud models',live.onDeviceOnly?'On-device only lock is active — cloud providers are blocked until you enable cloud mode in Privacy.':'Cloud providers are allowed for configured keys and CLIs.',open('Privacy','go','settings/privacy')),'remote services')+
    block('When your plan runs out',setting('Fallback','Failed runs stay visible with a retry option. There is no automatic provider switch.',muted('Off')))
}

function report(data,providerStatuses){
  const captions={
    ready:'All configured Ollama models were listed on this computer.',
    partial:'Some configured models were absent from the local server.',
    disabled:'No Ollama models are enabled.',
    missing:'None of the configured models were listed on the local server.',
    disconnected:'Could not reach the local Ollama service.',
    invalid:'The local service returned an unreadable model list.'
  }
  const extra=(providerStatuses||[]).map(st=>`<p>${icon(st.state==='connected'?'Check':'CircleHelp',14)} <strong>${h(st.name)}</strong> · ${h(st.detail)}</p>`).join('')
  return `<p>${h(captions[data.status]||captions.invalid)}</p>
    ${(data.available||[]).map(m=>`<p>${icon('Check',14)} ${h(m)}</p>`).join('')}
    ${(data.missing||[]).map(m=>`<p>${icon('CircleHelp',14)} ${h(m)} · unavailable</p>`).join('')}
    ${extra?`<hr>${extra}<small class="muted">${h(live.usageStatus)}</small>`:''}`
}

async function inspect(box){
  const out=$('.model-state',box)
  const control=$('[data-cmd=recheck]',box)
  out.setAttribute('aria-busy','true')
  control.disabled=true
  out.textContent='Checking providers…'
  try{
    const [data,prov]=await Promise.all([
      api('models'),
      api('models/providers/status').catch(()=>null)
    ])
    if(prov){
      live.installedClis=prov.installedClis||live.installedClis
      live.onDeviceOnly=!!prov.onDeviceOnly
      live.usageStatus=prov.usageStatus||live.usageStatus
    }
    if(out.isConnected)out.innerHTML=report(data,prov?.statuses)
  }catch(error){
    out.textContent=error.message
  }finally{
    out.setAttribute('aria-busy','false')
    control.disabled=false
  }
}

function checkRow(){
  return `<div class="setting-row"><div class="fill"><h4>Providers &amp; Ollama</h4>
    <div class="model-state" role="status"></div></div>${open('Check again','recheck')}</div>`
}
on('recheck',(_,el)=>inspect(el.closest('.dialog-body')))
on('check-models',()=>inspect(dialog('Local & configured models',checkRow()+
  '<p class="dialog-hint">Local tools are built in. Checking providers lists available models without sending chat history or prompts.</p>',{form:false})))

function openKeyDialog(existing){
  const kinds=keyCatalog.map(([k,label])=>`<option value="${h(k)}" ${existing?.kind===k?'selected':''}>${h(label)}</option>`).join('')
  const body=`${existing?`<input type="hidden" name="id" value="${h(existing.id)}"><p class="dialog-hint">Editing <strong>${h(existing.name)}</strong> (${h(existing.kind)}). Leave the key blank to keep the existing encrypted key.</p>`:
    `<label class="field"><span>Provider</span><select name="kind">${kinds}</select></label>`}
    ${field('name','Display name',existing?.name||'','maxlength="40" placeholder="Leave blank for default"')}
    ${field('endpoint','Base URL',existing?.endpoint||'','maxlength="255" placeholder="Default provider URL"')}
    <label class="field"><span>API key</span><input type="password" name="key" autocomplete="off" placeholder="${existing?.hasKey?'Saved — enter new key to rotate':'Paste provider API key'}"></label>
    <p class="dialog-hint">Stored encrypted via macOS Keychain (or AES-256-GCM fallback). Outbound URLs are SSRF-checked and remote calls respect On-device only.</p>
    ${footer(existing?'Save changes':'Save provider')}`
  dialog(existing?'Edit model provider':'Add model provider',body,{
    submit:async values=>{
      const payload={
        id:values.id||undefined,
        kind:existing?undefined:values.kind,
        name:values.name?.trim()||undefined,
        endpoint:values.endpoint?.trim()||undefined,
        enabled:true,
      }
      if(values.key?.trim())payload.key=values.key.trim()
      await api('models/providers',payload)
      toast('Provider saved.')
      await loadLiveProviders(true)
    }
  })
}

on('provider-key-add',()=>openKeyDialog(null))
on('provider-key-edit',id=>{
  const existing=live.providers.find(p=>p.id===id)
  if(existing)openKeyDialog(existing)
})
on('provider-key-remove',id=>{
  const existing=live.providers.find(p=>p.id===id)
  const label=existing?.name||id
  confirmAction(
    'Remove model provider?',
    `Remove "${label}" and delete its encrypted API key from local Keychain?`,
    'Remove provider',
    async ()=>{
      await apiDelete('models/providers/'+encodeURIComponent(id))
      toast('Provider removed.')
      await loadLiveProviders(true)
    },
    true,
  )
})
on('provider-cli-enable',async kind=>{
  await api('models/providers',{kind,enabled:true})
  toast('CLI provider enabled.')
  await loadLiveProviders(true)
})

function providerChoices(){
  return `<div class="setting-box">
    ${setting('OpenCode free models','Hosted models may use your prompts to improve their services. For private work, use Local tools or a model already running on your computer.',muted('Optional'))}
    ${checkRow()}
    ${keyCatalog.map(([kind,label])=>{
      const saved=live.providers.find(p=>p.kind===kind)
      return `<section class="key-row"><div class="setting-row">
        <div class="fill"><h4>${h(label)}</h4><p>${saved?(saved.hasKey?'Encrypted key saved':'Configured locally'):'Add an API key or local endpoint.'}</p></div>
        ${live.supported?open(saved?'Edit':'Configure',saved?'provider-key-edit':'provider-key-add',saved?.id||''):muted('Unavailable')}</div></section>`
    }).join('')}
    ${setting('Models',modelNames().join(', ')||'Local tools only. Connect Ollama, LM Studio, a CLI plan, or an API key above.')}
    ${setting('Agent browser','A read-only local reader is available on approved sites. It has no sign-in session.',muted('Local'))}</div>`
}

function hostSetup(cli,kind,glyph){
  const installed=live.installedClis.includes(kind)
  const enabled=live.providers.some(p=>p.kind===kind&&p.enabled)
  const picks=(live.recommended[kind]||[]).join(', ')
  return `<div class="setting-box host-setup" data-cli="${h(cli)}">
    ${setting(cli,'On this computer',installed&&!enabled&&live.supported?button('Enable','provider-cli-enable',kind,'primary'):muted(enabled?'Enabled':installed?'Installed':'Not found'),'',glyph)}
    <p class="dialog-hint flex"><i class="dot ${installed?'busy':''}"></i> ${installed?'Found on PATH':'Not installed on this computer'} · ${h(live.usageStatus)}</p>
    ${picks?`<p class="dialog-hint">Recommended models: ${h(picks)}</p>`:''}
    <div class="card">
      ${setting('How it runs',`${cli} runs locally in headless JSON mode with its own shell/file/web tools disabled so Mercury permissions remain enforced.`)}
      ${setting('Sign-in','Sign in directly in your terminal using the CLI’s own login command. Mercury never reads or stores your subscription password.')}
    </div>
  </div>`
}

on('provider',name=>{
  const entry=cliPlans.find(([title])=>title===name)
  if(!entry)return
  const [,cli,kind,glyph,desc]=entry
  const local=name===localPlan
  const setup=`<div class="provider-scroll" data-provider="${h(cli)}"><p class="dialog-hint">${h(desc)}</p>
    ${local?providerChoices():''}${hostSetup(cli,kind,glyph)}</div>`
  const body=dialog(name,setup,{form:false,cls:'side-sheet provider-sheet',width:450})
  if(local)return inspect(body)
})
