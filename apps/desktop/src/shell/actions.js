// The record of actions: what was approved, sent and changed, with a filter, a copy and a check.
import {api} from './api.js'
import {$,button,clock,date,dialog,h,on,select,toast} from './ui.js'
import {open,setting} from './settings-ui.js'
import {here} from '../place.ts'

export const recordSetting=()=>setting('Record of actions','What was approved, sent and changed on your behalf, and where it went.',open('Show record','action-record'))

const kinds=[['','Everything'],['approval','Approvals'],['refusal','Refusals'],['send','Sends'],['command','Commands'],
  ['file change','File changes'],['web read','Web reads'],['sync','Syncs'],['company push','Company sends'],
  ['assistant call','Outside assistants'],['screen action','Screen actions'],['browser','Agent browsers'],['sign-in','Sign-ins'],['disconnect','Disconnects'],['setting','Protection settings'],
  ['lock','Locks'],['unlock','Unlocks'],['restore','Restores'],['account deletion','Account deletions'],['break','Missing entries'],['check','To confirm'],['confirmed','Confirmations']]
const names={'approval':'Approved','refusal':'Refused','send':'Sent','command':'Command','file change':'File change',
  'web read':'Web read','sync':'Sync','company push':'Company send','assistant call':'Outside assistant','sign-in':'Sign-in',
  'disconnect':'Disconnected','setting':'Setting changed','lock':'Note locked','unlock':'Note unlocked','restore':'Restore',
  'account deletion':'Account deleted','break':'Entries missing','check':'To confirm','confirmed':'Confirmed','screen action':'Screen action','browser':'Agent browser'}
const keeps=[['30','30 days'],['90','90 days'],['365','1 year'],['1095','3 years'],['0','Forever']]

const when=stamp=>date(stamp)+' · '+clock(stamp)
const line=row=>{
  const detail=[row.destination,row.agent,row.model,row.decision,row.outcome].filter(Boolean).join(' · ')
  return `<div class="line"><span class="fill">${h(names[row.kind]||row.kind)} <small>${h(detail)}</small></span><small>${h(when(row.at))}</small></div>`
}
let kind='',shown=[],next=null,days=365

async function load(more){
  const query=new URLSearchParams({limit:'100'})
  if(kind)query.set('kind',kind)
  if(more&&next)query.set('before',next)
  const page=await api('actions?'+query)
  shown=more?shown.concat(page.entries):page.entries
  next=page.next
  days=page.days
}
function show(result=''){
  const options=keeps.some(([value])=>value===String(days))?keeps:keeps.concat([[String(days),days+' days']])
  dialog('Record of actions',
    `<p class="dialog-hint">Kept on ${here()}. It holds no message text, passwords or file contents. Deleting chats or workspaces keeps this record. Deleting your account removes it.</p>
    <div class="line">${select('kind','Show',kinds,kind,'data-actions="kind"')}${select('days','Keep for',options,String(days),'data-actions="days"')}</div>
    <div role="status">${result}</div>
    <div class="stack">${shown.map(line).join('')||'<p class="dialog-hint">Nothing recorded yet.</p>'}</div>
    <footer class="flex wrap">${next?button('Show older','action-record-more','','quiet'):''}<div class="fill"></div>
      ${button('Close','dismiss','','quiet')}${button('Check','action-record-check','','btn')}
      <a class="primary" href="/api/actions/export" download>Export</a></footer>`,
    {form:false,width:640,showClose:false,init:body=>{
      $('[data-actions="kind"]',body).onchange=async event=>{
        kind=event.target.value
        await load()
        show()
      }
      $('[data-actions="days"]',body).onchange=async event=>{
        await api('actions/keep',{days:Number(event.target.value)})
        await load()
        show()
        toast('Saved.')
      }
    }})
}
on('action-record',async()=>{
  kind=''
  await load()
  show()
})
on('action-record-more',async()=>{
  await load(true)
  show()
})
on('action-record-check',async()=>{
  await showCheck()
})
async function showCheck(){
  const check=await api('actions/verify',{})
  await load()
  const head=check.problems.length?'<strong>This record was changed.</strong>':
    check.unchecked?'<strong>The record could not be fully checked.</strong>':
    check.confirm.length?'<strong>Please confirm.</strong>':
    check.gaps.length?`<strong>A restore or missing entries are in this record.</strong> ${check.entries} entries checked.`:
    `<strong>Nothing was changed or removed.</strong> ${check.entries} entries checked.`
  const past=check.gaps.map(gap=>`Entry ${gap.entry}: ${gap.text} Noticed ${when(gap.at)}.`+
    (gap.by?` Confirmed by ${gap.by} on ${when(gap.confirmed)}.`:''))
  const ask=check.confirm.map(item=>`<p>${h(item.text)} ${button('I have seen this','action-record-confirm',String(item.entry),'quiet')}</p>`).join('')
  show(`<p>${head}</p>`+check.problems.concat(past,check.notes).map(text=>`<p>${h(text)}</p>`).join('')+ask)
}
on('action-record-confirm',async entry=>{
  await api('actions/confirm',{entry:Number(entry)})
  await showCheck()
})
