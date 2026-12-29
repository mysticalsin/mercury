// Settings, Who decides: the short rules, when somebody is away, and the card of a colleague's run
// that a rule gives to this person.
import {startOfDay} from './time.js'
import {s,action,get,all,agents,who,afterDraw} from './state.js'
import {weighed} from './weigh-card.js'
import {$,on,h,button,dialog,field,footer,select,date,clock,toast,confirmAction,dismiss} from './ui.js'
import {block,setting,open} from './settings-ui.js'
import {proposed} from './appcall.js'

const KINDS=[['refund','Refunds'],['payment','Payments'],['discount','Discounts'],['contract','Contracts'],['publishing','Publishing']]
// The server refuses an agent for these.
const PEOPLE_ONLY=['refund','payment','publishing']
const many=kind=>KINDS.find(k=>k[0]===kind)?.[1]||kind
const upTo=r=>r.limit==null?'':` up to ${r.unit==='%'?r.limit+'%':r.limit+' '+r.unit}`
const named=r=>r.agent?get(r.agent)?.name||'An agent':who(r.person)
const sentence=r=>r.agent?`${named(r)} may go ahead without asking.`:
  (r.person===s.ws.actor?'You decide.':`${named(r)} decides.`)+
  (r.backup?` When ${r.person===s.ws.actor?'you':'they'} are away: ${who(r.backup)}.`:'')
const away=person=>all('away').find(a=>a.person===person&&a.until>Date.now())

export function deciding(){
  const admin=s.ws.admin, mine=away(s.ws.actor)
  const rules=all('decisionRule').sort((a,b)=>a.of.localeCompare(b.of)||(a.limit??Infinity)-(b.limit??Infinity))
  const list=rules.map(r=>setting(many(r.of)+upTo(r),sentence(r),
    admin?button('Remove','rule-remove',r.id,'quiet',`aria-label="Remove the rule for ${h(many(r.of).toLowerCase()+upTo(r))}"`):'')).join('')
  const hints=admin?all('decisionHint'):[]
  const gone=s.ws.members.filter(m=>m.address!==s.ws.actor&&away(m.address))
    .map(m=>setting(who(m.address),'Away until '+date(away(m.address).until),'')).join('')
  return block('Rules',list||setting('No rules yet','The person who asked for the work decides, as before.',''),'',
      admin?button('Add a rule','rule-add','','btn'):'','',
      'For an action in a connected app. An amount over every limit goes to the workspace owner. A rule never lets an agent do more than its own permission.')+
    (hints.length?block('Proposed from your decisions',hints.map(r=>setting(many(r.of)+upTo(r),r.why,
      button('Add this rule','rule-hint',r.id,'quiet'))).join('')):'')+
    block('Away',setting('You',mine?`Away until ${date(mine.until)}, ${clock(mine.until)}. Whoever steps in decides for you.`:'Here. Rules that name you come to you.',
      mine?open('I’m back','away-back'):open('Set when you’re away','away-set'))+gone)
}

const value=(kind,id)=>id?kind+':'+id:''
on('rule-add',()=>{
  const people=s.ws.members.map(m=>[value('person',m.address),who(m.address)])
  const own=agents().filter(a=>a.permission==='Just do it').map(a=>[value('agent',a.id),a.name+' (agent)'])
  dialog('Add a rule',select('of','About',KINDS,'refund')+
    field('limit','Up to (leave empty for no limit)','','type="number" min="0" step="any"')+
    field('unit','Currency, or % for a discount','','maxlength="3" placeholder="EUR"')+
    select('decides','Who decides',[...people,...own],value('person',s.ws.actor))+
    select('backup','Who steps in when they are away',[['','The workspace owner'],...s.ws.members.map(m=>[m.address,who(m.address)])],'')+
    `<p class="dialog-hint">An agent is listed only when its permission is Just do it, and never for ${PEOPLE_ONLY.map(k=>many(k).toLowerCase()).join(', ')}.</p>`+
    footer('Add rule'),{submit:v=>{
      const [kind,id]=v.decides.split(/:(.*)/s)
      return action('decide.rule',{of:v.of,limit:v.limit===''?null:Number(v.limit),unit:v.limit===''?'':v.unit.trim(),
        person:kind==='person'?id:'',agent:kind==='agent'?id:'',backup:kind==='person'&&v.backup!==id?v.backup:''})
    }})
})
on('rule-remove',id=>{
  const rule=get(id)
  if(rule)confirmAction('Remove this rule?',many(rule.of)+upTo(rule)+'. '+sentence(rule),'Remove',()=>action('decide.remove',{id}))
})
on('rule-hint',async id=>{
  const hint=all('decisionHint').find(h=>h.id===id)
  if(!hint)return
  await action('decide.rule',{of:hint.of,limit:hint.limit,unit:hint.unit,person:hint.person})
  toast('Rule added')
})
on('away-set',()=>dialog('When are you back?',field('until','Back on','','type="date" required autofocus')+footer('Save'),{submit:v=>{
  const until=startOfDay(v.until)
  if(!(until>Date.now())){toast('Choose a later day.',true);return false}
  return action('decide.away',{until})
}}))
on('away-back',()=>action('decide.away',{until:0}))

/** What a colleague's run would send, with why it came to this person and what was prepared. */
export function decisionCard(d){
  const laid=d.view?proposed(d.view,d.text):d.text?`<pre data-proposed tabindex="0" dir="auto">${h(d.text)}</pre>`:''
  const yes=!d.hidden&&!d.secret
  return `<section class="decision stack" data-decided="${h(d.id)}">
    <strong>${h(d.question)}</strong>
    <p class="muted">${h(d.agentName)} · asked by ${h(d.from)}</p>
    <p>${h(d.why)}</p>
    ${d.asked?`<small>The request</small><p class="prewrap">${h(d.asked)}</p>`:''}
    ${d.hidden?'<p role="status">What would be sent comes from notes that are hidden from you, so you can only say no.</p>':laid}
    ${d.note?`<small>${h(d.note)}</small>`:''}
    ${d.secret?'<p role="status">Something here looks like a secret. It is hidden, and this request can only be declined.</p>':''}
    ${weighed(d,true)}
    ${(d.pieces||[]).map(p=>`<details><summary>${h(p.name)}</summary><pre dir="auto">${h(p.text)}</pre></details>`).join('')}
    <div class="flex end wrap">${button('No','decide-no',d.id,'quiet')}
      ${yes?button(h(d.verb||'Allow once'),'decide-yes',d.id,'primary'):''}</div>
  </section>`
}
// The card that was read, so that a newer one is never answered in its place.
let shown
// What others say arrives while the card is open. The request itself is never swapped under the reader.
afterDraw(()=>{
  const card=$('#dialog[open] [data-decided]'),latest=card&&get(card.dataset.decided)
  if(!latest||latest.id!==shown?.id||latest.jobVersion!==shown.jobVersion)return
  if(JSON.stringify(latest.weigh)===JSON.stringify(shown.weigh))return
  shown=latest
  card.outerHTML=decisionCard(latest)
})
on('decision',id=>{
  shown=get(id)
  if(!shown)return toast('This no longer waits for you.')
  dialog('Your decision',decisionCard(shown),{form:false,width:600})
})
for(const [cmd,choice] of [['decide-yes','approve'],['decide-no','deny']])on(cmd,async(id,el)=>{
  if(shown?.id!==id||el.disabled)return
  el.disabled=true
  try{
    await action('decision.answer',{id:shown.job,version:shown.jobVersion,choice})
    dismiss()
    toast(choice==='approve'?'You said yes':'You said no')
  }finally{el.disabled=false}
})

export const decisionTicket=(d,face,arrow)=>button(`${face}<span class="fill"><strong class="clip">${h(d.agentName)} · ${h(d.from)}</strong>
  <span class="clip">${h(d.question)}</span></span>${arrow}`,'decision',d.id,'ticket')
