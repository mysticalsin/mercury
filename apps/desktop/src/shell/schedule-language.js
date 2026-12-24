// Only a recognized cadence becomes an editable suggestion. No text here
// creates a job, authorizes a write or selects a room automatically.
export const days=['Monday','Tuesday','Wednesday','Thursday','Friday','Saturday','Sunday']
const timing=/^at\s+(\d{1,2})(?::(\d{2}))?(?:\s*(am|pm)\b)?(?=$|[,\s])/i
function readTime(input){
  const found=input.match(timing)
  if(!found)return
  let hour=+found[1]
  const minute=found[2]||'00'
  if(+minute>59||hour>23)return
  if(found[3]){
    if(hour<1||hour>12)return
    hour=hour%12+(found[3].toLowerCase()==='pm'?12:0)
  }
  return {at:String(hour).padStart(2,'0')+':'+minute,rest:input.slice(found[0].length)}
}
function daily(label){
  if(label==='day')return {frequency:'Daily'}
  if(label==='weekday'||label==='weeknight')return {frequency:'Weekdays',days:[0,1,2,3,4]}
  const order=days.findIndex(day=>day.toLowerCase()===label)
  if(order!==-1)return {frequency:'Weekdays',days:[order]}
}
export function parseSchedule(input){
  const text=input.trim()
  let settings,rest,match
  if((match=text.match(/^every\s+(?:(1|2|3|4|6|12)\s+)?hours?(?=$|[,\s])/i))){
    settings={frequency:'Hourly',at:'08:00',endHour:20,interval:Number(match[1]||1)}
    rest=text.slice(match[0].length)
    // Decline to strip a custom range we have not parsed.
    if(/^\s+(from|starting|between|at)\b/i.test(rest))return
  }else{
    if((match=text.match(/^every\s+([a-z]+)\s+/i))){
      settings=daily(match[1].toLowerCase())
    }else if((match=text.match(/^on the (\d{1,2})(?:st|nd|rd|th)? of (?:every|each|the) month\s+/i))){
      if(+match[1]<1||+match[1]>31)return
      settings={frequency:'Monthly',monthDay:+match[1]}
    }else if((match=text.match(/^once on (\d{4}-\d{2}-\d{2})\s+/i))){
      settings={frequency:'Once',onDate:match[1]}
    }
    if(!settings)return
    const time=readTime(text.slice(match[0].length))
    if(!time)return
    settings.at=time.at
    rest=time.rest
  }
  const prompt=rest.replace(/^[\s,]+/,'')
  return {settings,prompt}
}
// A cadence anywhere in a sentence, for a proposal the person reviews. The rest is the task.
export function findSchedule(sentence){
  const text=sentence.replace(/\b([ap])\.m\.?/gi,'$1m')
    .replace(/(\bat\s+\d{1,2}(?::\d{2})?(?:\s*[ap]m)?)[.!?;]+(?=\s|$)/gi,'$1')
  for(const {index} of text.matchAll(/\b(every|on the|once on)\b/gi)){
    const found=parseSchedule(text.slice(index))
    if(!found)continue
    const task=[text.slice(0,index),found.prompt].map(part=>part.replace(/^[\s,.;:]+|[\s,;:]+$/g,'')).filter(Boolean).join(' ')
    return {settings:found.settings,task:task.charAt(0).toUpperCase()+task.slice(1)}
  }
}
export function changeRequest(text){
  const change=text.match(/^change the schedule “(.+)” to\s+([\s\S]*)$/i)
  if(!change)return
  return {name:change[1],change:change[2].trim()}
}
export const isScheduledAsk=text=>/^Set up a schedule to /i.test(text)||!!changeRequest(text)||!!parseSchedule(text)

const escaped=text=>text.replace(/[.*+?^${}()|[\]\\]/g,'\\$&')
const names=(sentence,name)=>!!name&&new RegExp('(^|[^\\p{L}\\p{N}])'+escaped(name)+'($|[^\\p{L}\\p{N}])','iu').test(sentence)
/** Runs a time table can start in one day. */
export const runsADay=plan=>plan.frequency!=='Hourly'?1:
  Math.max(0,Math.floor((plan.endHour-Number(plan.at.slice(0,2)))/plan.interval))+1

/** A whole schedule from one sentence, each part with the reason for it. Every part can be changed. */
export function propose(sentence,{agent,agents,models,folders,zone}){
  const text=sentence.trim().replace(/^Set up a schedule to /i,'')
  const start=parseSchedule(text), found=start?{settings:start.settings,task:start.prompt}:findSchedule(text)
  const task=(found?.task||text).trim()
  const timing={frequency:'Daily',at:'07:00',interval:1,endHour:20,...found?.settings}
  const named=agents.find(a=>!a.lead&&names(text,a.name))
  const worker=named||agent
  const model=models.find(name=>names(text,name)||names(text,name.split(' · ')[1]))||''
  const address=text.match(/https?:\/\/[^\s,;]+[^\s,;.!?)]/i)?.[0]
  const folder=folders.find(f=>names(text,f.name))
  const sources=[...address?[{kind:'page',address}]:[],...folder?[{kind:'folder',id:folder.id}]:[],
    ...names(text,'notes')?[{kind:'notes'}]:[],...names(text,'knowledge')?[{kind:'knowledge'}]:[]]
  const news=/\b(new|news|changes?|changed|updates?|updated|since)\b/i.test(text)
  const look=news&&!!sources.length&&timing.frequency!=='Once'
  const ask=/\b(ask( me)? (first|before)|check with me|my (approval|yes))\b/i.test(text)
  const values={...timing,name:task.split(/\s+/).slice(0,7).join(' ').replace(/[.,;:!?]+$/,'').slice(0,80),prompt:task,
    agent:worker.id,model,look,sources,ask,perDay:0,zone}
  const used=model||worker.model
  const why=[
    ['Name',values.name,'The first words of the task.'],
    ['Instructions',task,found?'Your sentence without the time.':'Your sentence as written.'],
    ['Time',timing.frequency+' at '+timing.at+', '+zone,found?'The time you wrote, in your time zone.':'You named no time, so this is a starting point.'],
    ['Agent',worker.name,named?'You named it.':'The agent you are setting this up with.'],
    ['Model',used,model?'You named it.':'The agent’s own, as you named no other.'],
    ['Look first',look?'On':'Off',look?'You asked about what is new, and named where to look.':
      news?'Name a page, a folder, notes or knowledge to look at.':'Every time runs.'],
    ['Asks first',ask?'Always':worker.permission,ask?'You asked to be asked.':'No looser than the agent.'],
    // Saving a number here would hold back a faster time chosen later.
    ['Runs a day',String(runsADay(timing)),'What the time asks for. No separate limit is saved.'],
    ['Cost',used==='Local tools'?'No model charge':'Cost not known',
      used==='Local tools'?'Local tools ask no model.':'Mercury has no price list for this model.'],
  ]
  return {values,why}
}
