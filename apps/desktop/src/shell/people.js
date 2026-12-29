import {serverRow} from './server-line.js'
import {ValidationError} from './validation.js'
import {api} from './api.js'
import {s,action,all,get,afterDraw,switchWorkspace} from './state.js'
import {icon} from './icons.js'
import {$,$$,h,on,fire,button,ib,row,menu,dialog,dismiss,field,area,select,checkbox,footer,confirmAction,toast,guard,fail,rev,disabled,date} from './ui.js'
import './remove-person.js'
import {newLink} from './server-link.js'
import {tryServerSetting} from './try-server.js'
import {companySettings} from './company-connect.js'
import {sendingSettings} from './company-send.js'
import {onServer} from '../place.ts'
import {refused} from '../proof.ts'
import {block,setting,open,muted,imageInput,ownersOnly} from './settings-ui.js'

function person(m) {
  const manage=s.ws.role==='owner' && m.address!==s.ws.actor || s.ws.role==='admin' && m.role==='member'
  return `<div class="setting-row">${m.address===s.ws.actor&&s.ws.personal.photo?`<img class="avatar" src="${h(s.ws.personal.photo)}" alt="">`:`<span class="avatar">${h(m.name[0]?.toUpperCase())}</span>`}
    <div class="fill"><h4>${h(m.name)}${m.address===s.ws.actor?' (you)':''}</h4><p>${h(m.address)}</p></div>
    <span class="pill">${h(m.role)}</span>${manage?ib('Ellipsis','Manage '+m.name,'manage-person',m.address):''}</div>`
}
// Whoever holds a link can sign in as that person, so only the owner of the server makes one.
const makesLinks=()=>!!onServer()?.owner
const invited=i=>i.expired?'Expired on '+date(i.expires)+' · '+i.role:
  'Invited · '+i.role+(i.expires?' · until '+date(i.expires):'')
const firstName=address=>s.ws.members.find(m=>m.address===address)?.name.split(/\s+/)[0]
const teamNames=g=>g.people.map(firstName).filter(Boolean).join(', ')||'No one is in this team'
export function workspaceSettings(){
  const w=s.ws, admin=w.admin, logo=w.workspace.logo, groups=all('group')
  return block('Workspace',
    setting('Logo','',`<div class="flex">${logo?`<img class="logo" src="${h(logo)}" alt="">`:''}
    ${admin?open('Choose logo','logo')+(logo?ib('X','Remove logo','setting','workspace|logo|'):''):''}</div>`)+
    setting('Name','',admin?`<input value="${h(w.name)}" aria-label="Workspace name" data-focus="workspace-name" data-rename maxlength="80" required>`:ownersOnly(w.name))+
    setting('Company website',w.workspace.website||'No website yet',admin?open('Edit','site-url'):ownersOnly('')))+
    block('Teams',groups.length?groups.map(g=>setting(g.name,teamNames(g),admin?open('Manage','group',g.id):'')).join(''):
      setting('No teams yet','A team can be chosen as who sees an agent, a room, a Brain item or a page.'),'',admin?open('New team','group'):'')+
    block('People',w.members.map(person).join(''),'',admin&&onServer()?button(icon('UserPlus',14)+' Invite','invite','','btn'):'')+
    (onServer()?'':block('',serverRow('Invite and join')))+
    (w.invitations.length?block('Invitations',w.invitations.map(i=>setting(i.address,invited(i),
      w.role==='owner'||i.role==='member'?`<div class="flex">${!onServer()?'':(makesLinks()?open('New link','new-link',i.address):'')+(i.expired?open('Renew','renew-invite',i.address):open('Change','invite',i.address))}${open('Cancel','revoke',i.address)}</div>`:'')).join('')):'')+
    companySettings()+sendingSettings()+tryServerSetting()+
    block('Danger zone',setting('Delete workspace','Permanently remove agents, chats, files, schedules and Brain records. Notes, tasks and meetings stay.',
      w.role==='owner'?button('Delete workspace…','delete-workspace','','quiet danger'):muted('Owner only')))
}
on('logo',()=>imageInput('logo','workspace'))
document.addEventListener('keydown',e=>{
  if(!e.target.matches('[data-rename]'))return
  if(e.key==='Escape')e.target.value=s.ws.name
  if(e.key==='Enter'||e.key==='Escape')e.target.blur()
})
document.addEventListener('change',guard(async e=>{
  if(!e.target.matches('[data-rename]'))return
  const name=e.target.value.trim(), previous=s.ws.name
  if(!name){e.target.value=previous;return toast('Enter a workspace name.',true)}
  if(name===previous) return
  const key=s.ws.id
  try{await action('workspace.rename',{name,previous},{session:true})}
  catch(err){e.target.value=previous;throw err}
  const el=document.createElement('div')
  el.className='toast flex'
  el.innerHTML='Workspace renamed <button class="link">Undo</button>'
  $('button',el).onclick=guard(async()=>{
    el.remove()
    if(key===s.ws.id)await action('workspace.rename',{name:previous,previous:name},{session:true})
  })
  $('#alerts').append(el)
  setTimeout(()=>el.remove(),4500)
}))
// The invitation is stored by now, so "nothing was changed" would not be true of it.
const noLink=error=>toast('The invitation is saved, but no link was made. '+
  (error.message===refused?'':error.message+' ')+'Choose New link beside the invitation.',true)
// Makes the link somebody joins with and says so. Somebody who has a password here gets none: it would
// only set a new password, and they answer the invitation in their app.
async function joinLink(address){
  const written=address.trim().toLowerCase()
  if((await api('door/people')).some(p=>p.joined&&p.address===written))
    return void toast('Invitation saved. They already have a password here, so it waits in their app.')
  await newLink(address)
  return true
}
on('invite',address=>{
  const item=s.ws.invitations.find(i=>i.address===address)
  dialog(item?'Change invitation':'Invite people',field('address','Email address',item?.address,'type="email" required autofocus maxlength="200" '+(item?'readonly':''))+
    select('role','Role',s.ws.role==='owner'?[['member','Member'],['admin','Admin']]:[['member','Member']],item?.role)+
    `<p class="dialog-hint">${makesLinks()?'Somebody new here gets a one-time link from you to join with. Somebody who has a password here answers in their app. No email is sent.':
      onServer()?'No email is sent. Somebody without an account here needs a sign-in link, which the owner of the server makes.':
      'This creates an invitation in the local database. No email is sent. Only the matching server identity can see and accept it.'}</p>`+footer(item?'Save':'Invite'),{
      submit:async values=>{
        await action('people.invite',values)
        if(!onServer())return toast('Local invitation saved')
        if(!makesLinks())return toast('Invitation saved')
        try{
          if(!await joinLink(values.address))return
        }catch(error){
          dismiss()
          return noLink(error)
        }
        // The link took this dialog's place and stays.
        return false
      }
    })
})
on('renew-invite',async address=>{
  const item=s.ws.invitations.find(i=>i.address===address)
  await action('people.invite',{address,role:item.role})
  if(makesLinks())return joinLink(address).catch(noLink)
  toast('Invitation renewed for seven days')
})
on('revoke',address=>confirmAction('Cancel invitation?',address+' will lose this pending invitation.','Cancel invitation',()=>action('people.revoke',{address}),true))
on('manage-person',(address,el)=>{
  const member=s.ws.members.find(m=>m.address===address)
  const next=member.role==='admin'?'member':'admin'
  menu(el,(s.ws.role==='owner'?row('UserRoundCog','Make '+next,'change-role',next+'|'+address)+row('Star','Make owner','change-role','owner|'+address):'')+
    (makesLinks()?row('Link','New sign-in link','new-link',address):'')+
    row('Trash2','Remove from workspace','remove-person',address),{align:'end',width:240})
})
on('change-role',key=>{
  const [role,...pieces]=key.split('|')
  const address=pieces.join('|')
  confirmAction('Change role?',role==='owner'?'Transfer ownership to '+address+'? You will become an admin.':address+' will be an '+role+'.',
    'Make '+role,()=>action('people.role',{address,role},{session:true}))
})
const choicesForTeam=selected=>s.ws.members.map(m=>checkbox('people',
  h(m.name)+' <small>'+h(m.address)+'</small>',selected.includes(m.address),m.address)).join('')
const rosterKey=()=>JSON.stringify(s.ws.members.map(m=>[m.name,m.address]))
afterDraw(()=>{
  const el=$('#dialog[open] [data-team-roster]')
  if(!el)return
  if(!s.ws?.admin){dismiss();return}
  if(el.dataset.teamRoster===rosterKey())return
  const focused=el.contains(document.activeElement)?document.activeElement.value:null
  const selected=$$('input:checked',el).map(input=>input.value)
  el.dataset.teamRoster=rosterKey()
  el.innerHTML=choicesForTeam(selected)
  if(focused)($$('input',el).find(input=>input.value===focused)||$('input',el))?.focus({preventScroll:true})
})
// Saves run one after another, each on the version the one before it left.
let saving=Promise.resolve()
function saveMembers(id,people){
  saving=saving.then(async()=>{
    const group=get(id)
    if(!group)return
    await action('group.save',{name:group.name,people,...rev(group)})
  }).catch(err=>{
    // The boxes show what is stored.
    const roster=$('#dialog[open] [data-team-roster]')
    if(roster)roster.innerHTML=choicesForTeam(get(id)?.people||[])
    fail(err)
  })
  return saving
}
function changeMembers(form,id,people,previous,name){
  saveMembers(id,people).then(()=>{
    if(JSON.stringify(get(id)?.people)!==JSON.stringify(people))return
    // The note goes inside the dialog: nothing outside an open one can be clicked.
    const roster=$('[data-team-roster]',form)
    if(!form.isConnected||!roster)return
    $('[data-team-undo]',form)?.remove()
    const note=document.createElement('div')
    note.className='line'
    note.dataset.teamUndo=''
    note.setAttribute('role','status')
    note.innerHTML=`<small>${h(name)} saved</small><button type="button" class="link">Undo</button>`
    $('button',note).onclick=guard(async()=>{
      note.remove()
      await saveMembers(id,previous)
      const roster=$('[data-team-roster]',form)
      if(roster)roster.innerHTML=choicesForTeam(get(id)?.people||[])
    })
    roster.after(note)
  })
}
on('group',id=>{
  const group=get(id)
  const form=dialog(group?'Manage team':'New team',field('name','Name',group?.name,'required autofocus maxlength="80"')+
    `<div class="stack" data-team-roster="${h(rosterKey())}">${choicesForTeam(group?.people||[])}</div>
    ${group?'<p class="dialog-hint">Adding or taking out a person saves at once.</p>'+button('Delete team','group-delete',id,'quiet danger'):''}${footer()}`,{
      submit:async({name},form)=>{
        await saving
        const now=group&&get(id)
        await action('group.save',{name,people:new FormData(form).getAll('people'),...(now?rev(now):{})})
      }
    })
  if(!group)return
  let chosen=group.people
  form.onchange=event=>{
    if(event.target.name!=='people')return
    const previous=chosen
    chosen=new FormData(form).getAll('people')
    changeMembers(form,id,chosen,previous,group.name)
  }
})
on('group-delete',id=>confirmAction('Delete team?','What was shared with this team goes back to its owner alone, and work that relies on it stops. Members keep their workspace access.','Delete',()=>action('group.delete',rev(get(id))),true))
on('delete-workspace',()=>{
  const w=s.ws
  const form=dialog('Delete workspace?',`<p>Everyone will lose access to ${h(w.name)}. This permanently deletes its conversations, files and settings. Notes, tasks and meetings are not part of a workspace and are not deleted.</p>
    ${field('name','Type '+w.name+' to confirm','','required autocomplete="off"')}
    ${footer('Delete workspace','Cancel','disabled')}`,{
      submit:async ({name})=>{
        if(s.ws.id!==w.id) throw new ValidationError('Workspace changed.')
        await action('workspace.delete',{name,revision:w.revision},{reload:false})
        localStorage.removeItem('workspace-'+s.session.user.address)
        await switchWorkspace()
      }
    })
  const btn=$('[type=submit]',form)
  btn.classList.add('destructive')
  form.oninput=()=>btn.disabled=form.elements.name.value!==w.name
})
