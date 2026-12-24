import {s,all,get,action,navigate,refresh,path} from './state.js'
import {api} from './api.js'
import {icon} from './icons.js'
import {$,h,button,on,fire,field,area,footer,dialog,confirmAction,menu,row,guard,rev} from './ui.js'
import {localTools} from './local-tools.js'
import {block,setting,open,muted} from './settings-ui.js'
import {appDirectory} from './directory.js'
import {offered,runsTheCompany} from '../place.ts'

// Only the ways to sign in that are built.
const methods={'None':'','An API key':'apiKey','A bearer token':'bearer'}

export function connected(){
  const outside=all('outside')
  return block('Outside agents',(outside.length?outside.map(a=>setting(a.name,a.operator||a.url,open('Open','outside',a.id))).join(''):
    setting('No outside agents yet','These agents run on other servers. Add one by its Agent Card address. Mercury asks before it talks to a new address.')),'',button(icon('Cloud',15)+' Connect your agents','outside-form','','quiet'))+
    block('Access code',setting('Agent access code','Approving requests to join needs an online account, which Mercury does not have.',muted('Unavailable')))+
    (offered('assistants')?block('Your AI apps',setting('Manage AI tools','Keys that let Claude, ChatGPT, Codex and other programs on this computer use Mercury, and what each one may read.',open('Open','go','mind/connections/mcp',true))):'')
}
export function connections(){
  return appDirectory()+
    block('Import',setting('Import from ChatGPT or Claude','Review memories you paste into the Brain.',open('Import','import-memories'),'','Download'))+
    (offered('localTools')?localTools():'')+
    (offered('assistants')?block('Tools that read your Brain',setting('Connect a tool','Tools you trust on this computer can read shared items.',s.ws.admin?open('Local setup','brain-client'):muted('Admin only'),'','Plus'),'on this computer'):'')
}
on('brain-client',async(_,el)=>{
  const wid=s.ws.id
  const {knowledge,skills,revision}=await api(path()+'/brain-client')
  if(!el?.isConnected||s.ws?.id!==wid||!s.ws.admin)return
  const items=(list,cmd)=>list.map(v=>`<div class="line">${button(h(v.title||v.name),cmd,v.id,'link')}<small>${h(v.type||(v.builtIn?'Built-in':'Workspace'))}</small></div>`).join('')
  dialog('Read the Brain locally',`
    <p class="dialog-hint">A trusted local MCP client can start a read-only process for ${h(s.ws.name)}. Opening this preview connects nothing. Only use a client you trust with all the items below.</p>
    <div class="card stack">
      <strong>Approved knowledge · ${knowledge.length}</strong>
      ${items(knowledge,'knowledge')||'<small>No shared knowledge available.</small>'}
      <strong>Enabled skills · ${skills.length}</strong>
      ${items(skills,'skill')||'<small>No shared skills enabled.</small>'}
    </div>
    <p>Personal notes, room content, agent-specific material and items waiting for review stay out. Future changes apply to the next request.</p>
    <div class="line"><small>Snapshot ${revision}</small>${button(icon('RefreshCw',14)+' Refresh','brain-client','','quiet')}</div>
    <details><summary>Local process details</summary>
      <div class="stack"><p>A developer can start <code>local-brain brain-mcp</code> with these values.</p>
      ${field('workspace','Workspace ID',wid,'readonly')}
      <small>Set --workspace to the ID above, --db to the existing local database, --user to the owner or admin address and include --shared-read-only. The app cannot monitor external processes. Stop the client to end its session.</small>
      </div>
    </details>
  `,{form:false,width:490})
})
on('outside-menu',(_,el)=>menu(el,row('Plus','Add an outside agent','outside-setup'),{width:216}))
on('outside-setup',()=>{
  navigate('settings/connected')
  const show=()=>guard(fire)('outside-form')
  window.addEventListener('hashchange',show,{once:true})
})
on('outside-form',()=>{
  const form=dialog('Add an outside agent',`<p class="dialog-hint">Add an agent that runs on another server. Paste its Agent Card address. Nothing is contacted until you say yes.</p>
    ${field('url','Agent Card address','','placeholder="https://" type="url" required autofocus maxlength="2048" autocomplete="off" aria-describedby="card-address-help"')}
    <small id="card-address-help">Usually ends in /.well-known/agent-card.json</small>
    ${field('operator','Who runs it','','maxlength="100"')}
    <small>Optional. Its card usually says.</small>
    <input type="hidden" name="signIn" value="None">
    <div class="field"><span id="sign-in-label">How it signs you in</span>
      ${button('<span id="sign-in-value">None</span>'+icon('ChevronDown',13),'outside-methods','','method-choice','aria-labelledby="sign-in-label sign-in-value" aria-haspopup="menu" aria-expanded="false" aria-describedby="sign-in-help"')}</div>
    <div class="auth-method"></div>
    ${footer('Continue','Cancel','disabled')}`,{
      cls:'outside-form',width:450,submit:data=>mayTalk(data)
    })
  function update(){
    const auth=form.elements.signIn.value
    $('#sign-in-value',form).textContent=auth
    $('.auth-method',form).innerHTML=methods[auth]?
      field('key','Key','','type="password" required maxlength="4096" autocomplete="off" aria-describedby="sign-in-help"')+
      '<small id="sign-in-help">It is kept in your Keychain and sent only to this address, with your messages.</small>':
      '<small id="sign-in-help">No key is sent. No conversation history is shared.</small>'
    check()
  }
  const check=()=>{$('[type=submit]',form).disabled=!form.elements.url.value.trim()||Boolean(form.elements.key&&!form.elements.key.value.trim())}
  form.oninput=e=>e.target.name==='signIn'?update():check()
  update()
})
// The first card: nothing is asked of the other server before this yes.
function mayTalk({url,operator,signIn,key}){
  const card={url,operator,allow:true}
  confirmAction('Let Mercury talk to '+new URL(url).host+'?',
    'Mercury reads the description that '+url+' publishes. Nothing of yours is sent. You see it before the agent is added.',
    'Yes, ask it',async()=>add(await api(path()+'/outside-look',card),{...card,method:methods[signIn],key:key||''}))
  return false
}
// The second: what the other side says about itself, in its own words.
function add(about,card){
  // A way to sign in that its card does not name would fail with every message.
  const asked=Object.keys(methods).filter(name=>about.wants.includes(methods[name]))
  const wrong=asked.length?!about.wants.includes(card.method):about.wants.length&&!card.method
  const how=asked.length?'It asks for '+asked.map(name=>'a'+name.slice(1)).join(' or ')+'. Cancel, then choose that under How it signs you in.':
    'It asks for a key. Cancel, then choose how to sign in.'
  dialog('Add '+about.name+'?',`<p class="dialog-hint">${h(about.description||'It gives no description of itself.')}</p>
    <small>That is what it says about itself. Messages you write for it go to ${h(about.endpoint)}.</small>
    ${wrong?'<p>'+h(how)+'</p>':''}
    ${footer('Add agent','Cancel',wrong?'disabled':'')}`,{
    submit:async()=>{
      await api(path()+'/outside',card)
      await refresh()
    }
  })
}
on('outside-methods',(_,el)=>{
  const value=el.form.elements.signIn.value
  const popup=menu(el,Object.keys(methods).map(name=>button(`<span>${h(name)}</span>${name===value?icon('Check',15):''}`,
    'outside-method',name,'menu-item',`role="menuitemradio" aria-checked="${name===value}"`)).join(''),
    {width:el.offsetWidth,label:'How it signs you in'})
  $('[aria-checked=true]',popup).focus()
})
on('outside-method',method=>{
  const control=$('.method-choice')
  const input=control.form.elements.signIn
  input.value=method
  input.dispatchEvent(new Event('input',{bubbles:true}))
  control.focus()
})
on('outside',id=>{
  const obj=get(id)
  const posts=all('outsideTurn').filter(t=>t.agent===id)
  dialog(obj.name,`<p class="dialog-hint">${h(obj.description)}</p><small>${h(obj.operator||obj.url)}</small>
    ${posts.map(t=>`<div class="card stack"><strong>${h(t.prompt)}</strong><p>${h(t.result)}</p></div>`).join('')}
    ${area('prompt','New message','','required maxlength="6000"')}
    <small>Only the message above goes to ${h(obj.endpoint)}. This agent has no file, Brain, room or tool access.</small>
    <div class="line">${button('Disconnect','outside-delete',id,'quiet danger')}<button type="submit" class="primary">Review message</button></div>`,{
    submit:({prompt})=>confirmAction('Send this message to '+obj.name+'?',prompt,'Send',async()=>{
      await api(path()+'/outside/'+id,{prompt})
      await refresh()
      await fire('outside',id)
    })
  })
})
on('outside-delete',id=>confirmAction('Disconnect agent?','This also removes the local transcript.','Disconnect',()=>action('outside.remove',rev(get(id))),true))
