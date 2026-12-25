// What the owner of a server limits for everybody, what was used of it, and the switch that stops
// all agents. It stands where the models are set up. Also tells the server which zone this window
// is in, so that "Automatic" means the person's own time there and not the server's.
import {api} from './api.js'
import {s,afterDraw,draw,preference} from './state.js'
import {button,confirmAction,dialog,footer,h,on,toast} from './ui.js'
import {block,setting,muted,open} from './settings-ui.js'
import {onServer} from '../place.ts'

let told=''
afterDraw(()=>{
  const mine=s.ws?.personal
  if(!onServer()||typeof mine?.here!=='string')return
  const zone=Intl.DateTimeFormat().resolvedOptions().timeZone
  if(!zone||mine.here===zone||told===zone)return
  told=zone
  preference('personal',{here:zone}).catch(()=>{told=''})
})

// What the server last said. Asked once per visit to the page, and again on Refresh.
let report=null,asked=false,failed=''
async function load(){
  asked=true
  failed=''
  try{report=await api('limits')}catch(error){failed=error.message}
  draw()
}
window.addEventListener('workspace-changing',()=>{report=null;asked=false})
window.addEventListener('hashchange',()=>{if(location.hash!=='#settings/plans')asked=false})

const LIMITS=[
  ['personAtOnce','Runs at once, for each person','Never more than 3.'],
  ['allAtOnce','Runs at once, all together',''],
  ['personPerDay','Runs per day, for each person',''],
  ['allPerDay','Runs per day, all together',''],
  ['personTokens','Tokens per month, for each person',''],
  ['allTokens','Tokens per month, all together','']
]
// Kept in bytes and typed in GB. Empty is no limit.
const GB=1e9
const gigabytes=bytes=>(bytes/GB).toLocaleString('en-US',{maximumFractionDigits:2})+' GB'
const count=number=>Number(number).toLocaleString('en-US')
const many=(number,word)=>count(number)+' '+word+(number===1?'':'s')
const used=(runs,tokens)=>many(runs,'run')+' today · '+many(tokens,'token')+' this month'

export function companyLimits(){
  if(!onServer()?.owner)return ''
  if(!asked)load()
  if(failed)return block('Everybody’s use',setting('Could not be read',failed,button('Try again','limits-refresh','','quiet')))
  if(!report)return block('Everybody’s use','<p class="dialog-hint" role="status">Reading the limits…</p>')
  const {limits,people,room=[]}=report
  const stop=limits.stopped?
    setting('All agents are stopped','Nothing runs and nothing is asked of a model until you let them work again.',button('Let agents work again','agents-start','','primary')):
    setting('Agents are working','Stop all of them for everybody on this server. Runs under way end.',button('Stop all agents','agents-stop','','quiet danger'))
  return block('Limits',stop+
      LIMITS.map(([key,label])=>setting(label,'',muted(limits[key]?count(limits[key]):'No limit'))).join('')+
      setting('Room on the server, for each person','Their files, records and notes folder.',muted(limits.personRoom?gigabytes(limits.personRoom):'No limit'))+
      setting('Leaving the server','Whether words may go to a cloud model is one switch for everybody.',open('Open','go','mind/connections/models',true)),
      'for everybody on this server',button('Change limits','limits-change','','quiet'))+
    block('What was used',setting('Everybody',used(report.runsToday,report.tokensMonth))+
      people.map(p=>setting(p.name||p.address,used(p.runsToday,p.tokensMonth))).join(''),
      '',button('Refresh','limits-refresh','','quiet'),'',
      'Days and months are counted in UTC. Tokens are what each model provider reports, so one that reports none is not counted. An answer that was stopped or broke off is counted as an estimate. A question asked directly counts toward tokens, not runs.')+
    block('Room used',room.map(p=>setting(p.name||p.address,'',muted(gigabytes(p.bytes)))).join(''))
}

// The server refuses a change made from a page that shows old values. Then the new ones are read.
async function save(change,done){
  try{report=await api('limits',change)}
  catch(error){await load();throw error}
  toast(done)
  draw()
}
on('limits-refresh',load)
on('agents-stop',()=>confirmAction('Stop all agents?','Every run that is queued or under way ends, for everybody on this server. Scheduled times are skipped until you let agents work again.','Stop all agents',
  ()=>save({stopped:true},'All agents are stopped'),true))
on('agents-start',()=>save({version:report.limits.version,stopped:false},'Agents work again'))
on('limits-change',()=>{
  // What the fields are filled from, so that a change made meanwhile is not undone.
  const {version}=report.limits
  dialog('Limits for this server',`<p class="dialog-hint">Leave a field at 0 for no limit.</p>
    ${LIMITS.map(([key,label,hint])=>`<label class="field">${h(label)}<input name="${key}" type="number" min="0"${key==='personAtOnce'?' max="3"':''} step="1" value="${report.limits[key]}" required></label>${hint?`<p class="dialog-hint">${h(hint)}</p>`:''}`).join('')}
    <label class="field">Room for each person, in GB<input name="personRoom" type="number" min="0" step="any" value="${report.limits.personRoom?report.limits.personRoom/GB:''}"></label><p class="dialog-hint">Leave it empty for no limit.</p>
    ${footer('Save')}`,{submit:values=>save({version,personRoom:Math.round(Number(values.personRoom||0)*GB),
      ...Object.fromEntries(LIMITS.map(([key])=>[key,Number(values[key])]))},'Limits saved')})
})
