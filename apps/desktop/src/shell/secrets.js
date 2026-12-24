import {all,get,action,agents} from './state.js'
import {api} from './api.js'
import {h,button,on,field,footer,dialog,confirmAction,rev} from './ui.js'
import {block,setting,open} from './settings-ui.js'
import {here} from '../place.ts'

// Settings, Secrets. The value goes to Mercury once and never comes back to this window.
const names=(ids,list)=>ids.map(id=>list.find(one=>one.id===id)?.name).filter(Boolean)
// A call needs an agent and an app that are both ticked.
const used=secret=>{
  const who=names(secret.agents,agents())
  if(!who.length)return 'No agent may use it.'
  return secret.apps.length?'Used by '+who.join(', ')+'.':'No app may use it, so it cannot be used.'
}
const line=secret=>{
  const missing=secret.here?'':' The value is not on '+here()+'. Enter it again.'
  return setting(secret.name,`Only for ${secret.address}. ${used(secret)}${missing}`,
    open('Edit','secret-form',secret.id))
}

export function secrets(){
  const kept=all('secret')
  return block('Your secrets',(kept.length?kept.map(line).join(''):
    setting('No secrets yet','Save a key or token here. An agent writes its name where the value belongs, and Mercury puts the value in only when the call leaves for its address.')),
    '',button('Add a secret','secret-form','','quiet'))
}

const boxes=(title,key,list,chosen,empty)=>`<fieldset><legend>${h(title)}</legend>${list.map(one=>
  `<label class="check"><input type="checkbox" name="${key}:${h(one.id)}" ${chosen.includes(one.id)?'checked':''}> ${h(one.name+(one.account?' ('+one.account+')':''))}</label>`).join('')||`<small>${h(empty)}</small>`}</fieldset>`

on('secret-form',async id=>{
  const secret=id?get(id):null
  // Without the list, saving would untick every app, so the dialog stays shut and says why.
  const {connections=[]}=await api('connections')
  dialog(secret?secret.name:'Add a secret',`
    ${field('name','Name',secret?.name||'','required maxlength="60" autocomplete="off"')}
    ${field('value',secret?.here?'New value':'Value','',`type="password" autocomplete="new-password" maxlength="4096" minlength="8"${secret?.here?'':' required'}`)}
    ${secret?.here?'<small>Leave empty to keep the value. A new address needs the value again.</small>':''}
    ${field('address','Address it belongs to',secret?.address||'','type="url" required maxlength="2048" placeholder="https://api.example.com" autocomplete="off"')}
    ${boxes('Agents that may use it','agent',agents(),secret?.agents||[],'No agents yet.')}
    ${boxes('Connected apps it may be used with','app',connections,secret?.apps||[],'No connected apps yet. Connect one first.')}
    <small>Kept locked on ${here()}. It is not filled into website sign-in forms.</small>
    ${secret?`<div class="line">${button('Delete','secret-delete',id,'quiet danger')}</div>`:''}
    ${footer('Save')}`,{submit:async(data,form)=>{
      const picked=key=>[...form.querySelectorAll(`input[name^="${key}:"]:checked`)].map(box=>box.name.slice(key.length+1))
      await action(secret?'secret.change':'secret.add',{...(secret?rev(secret):{}),name:data.name,value:data.value||'',
        address:data.address,agents:picked('agent'),apps:picked('app')})
    }})
})
on('secret-delete',id=>confirmAction('Delete this secret?','Agents can no longer use it, and its value is removed from '+here()+'.','Delete',
  ()=>action('secret.remove',rev(get(id))),true))
