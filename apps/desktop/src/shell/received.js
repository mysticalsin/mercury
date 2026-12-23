// What a program outside Mercury sent: a summary of a conversation, an agent or a skill.
// It waits here, and nothing is kept, hired or switched on until the person does it.
import {s,get,action} from './state.js'
import {$,on,h,button,dialog,dismiss,field,area,select,footer,rev,toast} from './ui.js'
import {icon} from './icons.js'
import {reviewInstructions} from './import-agent.js'
import {reviewSkill} from './skills.js'

const kinds={conversation:'Conversation to keep',agent:'Agent to review',skill:'Skill to review'}

export const receivedTicket=card=>button(`${icon('Download',20)}<span class="fill">
  <strong class="clip">${h(card.agentName)} · ${h(kinds[card.type])}</strong><span class="clip">${h(card.title)}</span></span>`+
  icon('ChevronRight',14),'received',card.id,'ticket')

const note=card=>`<p class="dialog-hint">${h(card.agentName)}, a program outside Mercury, sent this.</p>
  ${card.warning?`<p role="status" class="danger">${h(card.warning)}</p>`:''}`
const dismissButton=card=>button('Dismiss','received-dismiss',card.id,'quiet danger')

on('received',id=>{
  const card=get(id)
  if(!card)return toast('This is no longer here.',true)
  if(card.type!=='conversation')return dialog(kinds[card.type],`${note(card)}
    <h3>${h(card.title)}</h3><pre tabindex="0">${h(card.text)}</pre>
    <p class="dialog-hint">Open shows the usual preview. This card stays until you dismiss it.</p>
    <div class="flex end">${dismissButton(card)}${button('Open','received-open',card.id,'primary')}</div>`,{form:false,width:560})
  const scopes=[['private','Just me'],['workspace',s.ws.admin?'Workspace':'Suggest to the workspace']]
  dialog(kinds.conversation,`${note(card)}
    <p class="dialog-hint">Nothing is in the Brain yet. Read it, change what is wrong, then save.</p>
    ${field('title','Title',card.title,'required maxlength="180"')}
    ${area('summary','Summary',card.summary,'required maxlength="8000" rows="8"')}
    ${area('decisions','Decisions, one on each line',card.decisions.join('\n'),'maxlength="4000" rows="4"')}
    ${area('sources','Sources, one on each line',card.sources.join('\n'),'maxlength="4000" rows="3"')}
    ${select('scope','Visible to',scopes,'private')}
    ${dismissButton(card)}
    ${footer('Save to the Brain')}`,{width:600,submit:async values=>{
      await action('received.save',{...rev(card),...values})
      toast('Saved to the Brain.')
    }})
})
on('received-open',id=>{
  const card=get(id)
  if(!card)return
  return card.type==='agent'?reviewInstructions(card.text,card.title):reviewSkill(card.title,card.text)
})
on('received-dismiss',async id=>{
  const card=get(id)
  if(!card)return
  await action('received.dismiss',rev(card))
  dismiss()
})
