import {s} from './state.js'
import {findModels} from './models.js'
import {icon} from './icons.js'
import {$,h,button,on,dialog} from './ui.js'
import {block,setting,open,muted} from './settings-ui.js'

const localPlan='OpenCode free models, Ollama'
const providers={
  'Your Claude plan':['Claude Code','Sun','Claude plans use Claude Code, Anthropic’s command-line app. No Claude account is connected here.'],
  'Your ChatGPT plan':['Codex','Sparkles','ChatGPT plans use Codex, OpenAI’s coding agent. This workspace has no access to a ChatGPT account.'],
  [localPlan]:['OpenCode','SquareTerminal','OpenCode is not connected. Mercury can use Ollama or LM Studio on this computer without it. It downloads no models.'],
  'Your Google AI plan':['Antigravity CLI','Star','Gemini uses the Antigravity CLI with a Google AI account. Mercury cannot use it yet.'],
  'Your Grok plan':['Grok Build','X','Grok uses Grok Build with a Grok plan or xAI key. Neither is connected here.']
}
const keys=['OpenCode Zen','OpenCode Go','OpenAI','Anthropic','Google Gemini','OpenRouter','xAI','Groq','DeepSeek','Mistral']
const accountLimit='This app does not sign into external accounts. Your sign-ins in other apps are not affected.'
const symbol=glyph=>`<span class="symbol">${icon(glyph,16)}</span>`
const modelNames=()=>s.session.capabilities.models.slice(1)
const ollamaDescription=()=>modelNames().length?
  modelNames().length+(modelNames().length===1?' model':' models')+' ready for your agents.':'No model found yet. Start Ollama or LM Studio, then check again.'
export function plans(){
  const rows=Object.entries(providers).map(([name,[,glyph,desc]])=>{
    const local=name===localPlan
    return button(`${symbol(glyph)}<div class="fill"><h4>${h(name)}</h4>
      <p>${h(local?ollamaDescription():desc)}</p></div>
      ${icon('ChevronRight',15)}`,
    'provider',name,'setting-row provider-row'+(local?' local':''),'aria-haspopup="dialog"')
  }).join('')
  return block('Your plans',rows,
    'for agents on this computer',open('Check again','check-models'),'provider-list')+
    block('Your API keys',setting('Keys and model servers','Add an API key or a model server under Mind, Models.',open('Open','go','mind/connections/models',true)),'your provider bills you')+
    block('On Mercury',setting('Cloud models','Hosted runs and plan credits require a connected account.',open('Billing','go','settings/billing')),'remote services')+
    block('When your plan runs out',setting('Fallback','Failed runs stay visible with a retry option. There is no automatic provider switch.',muted('Off')))
}
function report(data){
  const captions={
    ready:'Your agents can use these models now.',
    partial:'Some of the models you set up were not found.',
    disabled:'No Ollama models are enabled.',
    none:'No model answered. Start Ollama or LM Studio on this computer, then check again.',
    missing:'None of the models you set up were found.',
    disconnected:'Could not reach the local Ollama service.',
    invalid:'The local service returned an unreadable model list.'
  }
  return `<p>${h(captions[data.status]||captions.invalid)}</p>
    ${(data.available||[]).map(m=>`<p>${icon('Check',14)} ${h(m)}</p>`).join('')}
    ${(data.missing||[]).map(m=>`<p>${icon('CircleHelp',14)} ${h(m)} · unavailable</p>`).join('')}`
}
async function inspect(box){
  const out=$('.model-state',box)
  const control=$('[data-cmd=recheck]',box)
  out.setAttribute('aria-busy','true')
  control.disabled=true
  out.textContent='Checking providers…'
  try{
    const data=await findModels()
    if(out.isConnected)out.innerHTML=report(data)
  }catch(error){
    out.textContent=error.message
  }finally{
    out.setAttribute('aria-busy','false')
    control.disabled=false
  }
}
function checkRow(){
  return `<div class="setting-row"><div class="fill"><h4>Your models</h4>
    <div class="model-state" role="status"></div></div>${open('Check again','recheck')}</div>`
}
on('recheck',(_,el)=>inspect(el.closest('.dialog-body')))
on('check-models',()=>inspect(dialog('Local models',checkRow()+
  '<p class="dialog-hint">Local tools are built in. This check only asks which models are there. It does not run one or download anything.</p>',{form:false})))

function providerChoices(){
  return `<div class="setting-box">
    ${setting('OpenCode free models','Hosted models may use your prompts to improve their services. For private work, use Local tools or a model already running on your computer.',muted('Disconnected'))}
    ${checkRow()}
    ${setting('GitHub Copilot','Mercury cannot sign in to GitHub yet.',muted('Unavailable'))}
    ${keys.map(key=>`<section class="key-row"><div class="setting-row">
      <div class="fill"><h4>${h(key)}</h4><p>Requires a key from your provider.</p></div>
      ${muted('Not set up here')}</div></section>`).join('')}
    <p class="dialog-hint">Add keys under Mind, Models.</p>
    ${setting('Models',modelNames().join(', ')||'Local tools only. Start Ollama or LM Studio, then check again. Mercury does not install models.')}
    ${setting('Agent browser','A read-only local reader is available on approved sites. It has no sign-in session.',muted('Local'))}</div>`
}
function hostSetup(cli,glyph){
  const signedOut=cli==='Codex'
  const hostInfo=signedOut?'This workspace has no Codex installation to manage or remove.':
    'Mercury cannot install or update '+cli+'.'
  return `<div class="setting-box host-setup" data-cli="${h(cli)}">
    ${setting(cli,'On this computer','','',glyph)}
    <p class="dialog-hint flex"><i class="dot"></i> Not set up</p>
    <div class="card">
      ${setting(cli,hostInfo)}
      ${setting('Use another installation','Mercury cannot open another installation yet.')}
      ${signedOut?setting('Not signed in','Mercury cannot sign in to ChatGPT yet.','','plan-signin'):''}
    </div>
  </div>`
}
function accountControls(cli){
  if(cli==='Grok Build')return ''
  return `<div class="setting-box">
    ${cli==='Codex'?`<div class="plan-account"><h4>ChatGPT</h4>
      <p class="dialog-hint">Signed out. No ChatGPT account is connected.</p>
    </div>`:''}
    <p class="dialog-hint">${h(accountLimit)}</p></div>`
}
on('provider',name=>{
  const [cli,glyph,desc]=providers[name]
  const local=name===localPlan
  const setup=`<div class="provider-scroll" data-provider="${h(cli)}"><p class="dialog-hint">${h(desc)}</p>
    ${local?providerChoices():accountControls(cli)}${hostSetup(cli,glyph)}</div>`
  const body=dialog(name,setup,{form:false,cls:'side-sheet provider-sheet',width:450})
  if(local)return inspect(body)
})
