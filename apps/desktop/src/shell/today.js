// Today and the week, as the server makes them by rules from what is there. Every line opens where it
// comes from. Nothing is sent from here: a message to somebody is copied by the person.
import {serverRestored} from './server-restored.js'
import {s,all,get,waiting,action,afterDraw,draw,navigate,openJob} from './state.js'
import {api} from './api.js'
import {$,on,fire,h,button,empty,dialog,footer,segment,toast} from './ui.js'
import {frame} from './shell.js'
import {ticket} from './attention.js'
import {dayWords} from './time.js'
import {here} from '../place.ts'
import {dayTyped} from '../typed.ts'
import {taskForm} from './task-form.js'

let held=null, asked=''
const SHOWN=6

const zone=()=>s.ws.personal.zone==='Automatic'?Intl.DateTimeFormat().resolvedOptions().timeZone:s.ws.personal.zone
const week=()=>s.id==='week'
const stamp=()=>[s.ws.id,s.ws.revision,week()].join('|')

async function read(){
  const now=stamp(), wantsWeek=week()
  asked=now
  let next
  try {next={page:await action(wantsWeek?'today.week':'today.read',{zone:zone()},{reload:false})}}
  catch(error) {next={error:error.message}}
  if(asked!==now)return
  held={...next,wid:s.ws.id,week:wantsWeek}
  if(s.page==='today')draw()
}
afterDraw(()=>{
  if(!s.ws)return
  // Read again when the page is opened and when something changed. Nothing is asked from elsewhere.
  if(s.page!=='today')asked=''
  else if(asked!==stamp())read()
})
window.addEventListener('workspace-changing',()=>{held=null;asked=''})

// A line stands for what it says, so a button finds it again after the page was read anew.
const lines=new Map()
const named=line=>{lines.set(line.key,line);return line.key}
const act=(label,cmd,line,cls='quiet',about=label)=>button(label,cmd,named(line),cls,`aria-label="${h(about+': '+(line.text||line.title))}"`)
// An event of the Mac's calendar has nothing to open here, so it is named and no more.
const source=line=>line.store==='calendar'?`<small>${h(line.sourceTitle)}</small>`:
  button(h(line.sourceTitle||line.source),'today-open',named(line),'link',`aria-label="${h('Open the source: '+(line.text||line.title))}"`)
const section=(title,body,none)=>`<section class="brain-slot"><h3>${title}</h3>${body?`<ul class="day-lines">${body}</ul>`:`<p class="upkeep-empty">${none}</p>`}</section>`
const from=line=>`<div class="flex wrap">${source(line)}${line.date?`<small>${h(dayWords(line.date))}</small>`:''}</div>`
const row=(said,does='')=>`<li><div class="said">${said}</div>${does?`<div class="flex wrap">${does}</div>`:''}</li>`
const plain=(line,does='')=>row(`<span>${h(line.text)}</span>${from(line)}`,does)

function step(line){
  if(line.step==='decide'){
    const item=get(line.source)
    return item?ticket(item):''
  }
  if(line.step==='ask')return act('Write to them','today-draft',line,'btn')
  if(line.step==='add')return act('Add a task','today-add',line,'btn')
  if(line.step==='open')return act('Open','today-open',line,'btn')
  return line.store==='todo'?act('Open the to-do','today-open',line,'btn'):act('Mark done','today-done',line,'btn')
}
// What waits for an answer is its own card, over the whole width.
const first=line=>line.step==='decide'?`<li><div class="said">${step(line)}</div><div class="flex wrap">${act('Not today','today-aside',line)}</div></li>`:
  row(`<strong>${h(line.text)}</strong>${from(line)}`,step(line)+act('Not today','today-aside',line))
const task=t=>row(`<span>${h(t.title)}</span>${t.owner?`<small> · ${h(t.owner)}</small>`:''}${from(t)}`,`<label><small>Due</small>
    <input type="date" data-today-due="${h(named(t))}" data-focus="due:${h(t.key)}" value="${h(t.due)}" aria-label="${h('Due day: '+t.title)}"></label>
  ${t.from==='task'?act('Edit','today-edit',t):''}${act('Mark done','today-done',t,'btn')}`)
const tasked=list=>list.map(t=>task({...t,text:t.title})).join('')
const theirs=line=>plain(line,`<label><small>Ask again</small>
    <input type="date" data-today-ask="${h(named(line))}" data-focus="ask:${h(line.key)}" value="${h(line.askOn)}" aria-label="${h('Ask again: '+line.text)}"></label>
  ${act('Write to them','today-draft',line)}${line.store==='todo'?'':act('Received','today-received',line,'btn')}`)
// What was said to have arrived, so that a slip can be taken back.
const arrived=list=>list?.length?section('Received',list.map(line=>row(`<span>${h(line.text)}</span>`,act('Not received','today-not-received',line))).join(''),''):''

function today(page){
  const needs=waiting()
  // What stands above is not listed a second time.
  const above=new Set(page.first.filter(line=>line.store==='needs'||line.store==='todo').map(line=>line.source))
  const rest=needs.filter(item=>!above.has(item.id))
  return `${section('Most pressing',page.first.map(first).join(''),'Nothing is pressing.')}
    ${needs.length&&!rest.length?'':section('Needs you',rest.slice(0,SHOWN).map(item=>`<li>${ticket(item)}</li>`).join(''),'Nothing waits for your answer.')}
    ${needs.length>SHOWN?`<p>${button(`All ${needs.length} on Canvas`,'go','canvas','link')}</p>`:''}
    ${section('Meetings today',page.meetings.map(line=>plain(line)).join(''),'No meeting is written down for today.')}
    ${section('Tasks',tasked(page.tasks),'No task is due today or without a day.')}
    ${page.moreTasks?`<p>${button(`${page.moreTasks} more in Tasks`,'go','mind/tasks','link')}</p>`:''}
    ${page.given?.length?section('Given to others',tasked(page.given),''):''}
    ${page.byYou?.length?section('Promised by you',page.byYou.map(line=>plain(line)).join(''),''):''}
    ${section('Promised to you',page.theirs.map(theirs).join(''),'No promise to you was recognized in your notes and meetings.')}
    ${arrived(page.received)}
    ${page.unattended.length?section('Dates nobody is on',page.unattended.map(line=>plain(line,act('Add a task','today-add',line,'btn'))).join(''),''):''}
    ${section('What changed',page.changed.map(line=>plain(line)).join(''),'Nothing changed in the last day.')}
    ${habits(page.learning)}`
}
const habits=({on:learning})=>`<section class="brain-slot"><h3>Learning</h3>
  <p class="dialog-hint">${learning?`Mercury notes what you open and set aside here, to order what is most pressing. The notes stay on ${h(here())}.`:
    'Mercury learns nothing about what you open. A line you set aside is still kept until Clear history, so that it stays off what is most pressing.'}</p>
  <div class="flex wrap">${button(learning?'Stop learning':'Start learning','today-learning',learning?'':'on','btn')}
    ${button('Clear history','today-clear','','quiet')}</div></section>`
// Two sources that disagree. Which one is right is chosen where all such pairs stand.
const two=pair=>row(pair.map(line=>`<span>${h(line.text)}</span>${from(line)}`).join(''),
  button('Choose','go','brain/records','btn',`aria-label="${h('Choose: '+pair[0].text)}"`))
function weekly(page){
  const part=(title,list,none)=>section(title,list.map(line=>plain(line)).join(''),none)
  return `<p class="day-range"><small>${h(dayWords(page.from))} to today</small></p>
    ${part('Decided',page.decided,'No decision is written down this week.')}
    ${part('Promised by you',page.byYou,'No open promise of yours is written down.')}
    ${part('Promised to you',page.toYou,'Nobody owes you anything that is written down.')}
    ${part('Late',page.late,'Nothing is late.')}
    ${section('Disagreeing',page.disagreeing.map(two).join(''),'No two of your sources disagree.')}
    ${part('New this week',page.new,'Nothing new this week.')}`
}
export function todayPage(){
  const now=held&&held.wid===s.ws.id&&held.week===week()?held:null
  lines.clear()
  const body=!now?'<div class="load" role="status">Reading your day…</div>':
    now.error?empty('WifiOff','Couldn’t read your day',now.error,button('Retry','today-retry','','btn')):
    week()?weekly(now.page):today(now.page)
  return frame('',`<header class="page-title"><h4>Today</h4><span class="fill"></span>
    ${segment([['today','Day'],['today/week','Week']],week()?'today/week':'today','go','Today or the week')}</header>
    <div class="canvas-body" data-scroll="today"><div class="brain-directory">${serverRestored()}${body}</div></div>`,'today-page')
}

// Read again although nothing in the workspace moved: a file changed, or the person asked.
const again=()=>{asked='';draw()}
on('today-retry',again)
const about=line=>line.store+':'+line.source
const opens={
  note:id=>navigate('mind/notes/open:'+encodeURIComponent(id)),
  meeting:id=>navigate('mind/meetings/open:'+encodeURIComponent(id)),
  task:()=>navigate('mind/tasks'),
  knowledge:(id,el)=>fire('knowledge',id,el),
  todo:id=>openJob(get(id)),
  needs:()=>navigate('canvas'),
}
on('today-open',async(key,el)=>{
  const line=lines.get(key)
  if(!line)return
  await action('today.opened',{about:about(line)},{reload:false})
  await opens[line.store]?.(line.source,el)
})
async function set(line,change){
  const found=line.version?line:(await action('tasks.list',{},{reload:false})).tasks.find(t=>t.key===line.key)
  if(!found)return toast('This task changed. Look again.',true)
  try {await action('tasks.set',{key:found.key,version:found.version,zone:zone(),...change})}
  finally {again()}
}
on('today-done',async key=>{
  const line=lines.get(key)
  if(!line)return
  await set(line,{status:'done'})
  toast('Done')
})
on('today-edit',key=>{
  const t=lines.get(key)
  if(t)taskForm({id:t.source,version:t.version,title:t.title,due:t.due,owner:t.owner,priority:t.priority},again)
})
on('today-aside',async key=>{
  const line=lines.get(key)
  if(line)await action('today.aside',{key:line.key,about:about(line),zone:zone()})
})
on('today-add',async key=>{
  const line=lines.get(key)
  if(!line)return
  await api('tasks',{title:line.text.slice(0,160),due:line.date||undefined})
  toast('Task added')
  again()
})
const receive=async(key,received)=>{
  const line=lines.get(key)
  if(line)await action('today.received',{key:line.key,received})
}
on('today-received',key=>receive(key,true))
on('today-not-received',key=>receive(key,false))
on('today-draft',key=>{
  const line=lines.get(key)
  if(!line?.draft)return
  dialog('A message to send yourself',`<p class="dialog-hint">Nothing is sent from here. Copy the words and send them the way you usually do.</p>
    <textarea name="draft" rows="6" aria-label="Message">${h(line.draft)}</textarea>${footer('Copy','Close')}`,{
    submit:async values=>{
      await navigator.clipboard.writeText(values.draft)
      toast('Copied')
    }
  })
})
on('today-learning',value=>action('today.learning',{on:!!value}))
on('today-clear',async()=>{
  await action('today.clear',{})
  toast('History cleared')
})
for(const type of ['keydown','change','focusout'])document.addEventListener(type,e=>{
  const due=e.target.dataset?.todayDue, ask=e.target.dataset?.todayAsk
  const line=lines.get(due??ask)
  if(!line)return
  dayTyped(type,e.target,e.key,day=>{
    if(due!==undefined)set(line,{due:day}).catch(error=>toast(error.message,true))
    else if(day)action('today.ask',{key:line.key,day}).catch(error=>toast(error.message,true))
  })
})
