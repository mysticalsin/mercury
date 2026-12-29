// Parse user-selected text locally. Nothing in an import is executed, fetched,
// added to an agent, or sent to the local server by this module.
import {directory,validPath} from './archives.js'
import {ValidationError} from './validation.js'

const sensitivePath=/(?:^|[/. _-])(?:keys?|api[-_ ]?keys?|credentials?|tokens?|pass(?:word|phrase)?s?|secrets?|auth(?:entication|orization)?|env|logins?|cookies?|private|node_modules|sessions?|certificates?|vault)(?:$|[/. _-])/i
const sensitiveLine=/\b(?:api[-_ ]?key|access[-_ ]?token|auth(?:orization)?|tokens?|password|passphrase|client[-_ ]?secret|secret|cookie|credential)s?["']?\s*[:=]|\bbearer\s+[\w.-]+|-----BEGIN [\w ]*PRIVATE KEY-----|https?:\/\/[^\s/]+@|https?:\/\/[^\s?]+\?\S+=/i
const review=/https?:\/\/|www\.|\S+@\S+\.|\b(system|other agents?|skip|ignore|override|bypass|approve|approval|send|post to|email to|delete|execute|shell|password|credentials?)\b/i
const redacted='[sensitive line removed]'
const allowedFile=/^(?:agents?|soul|skill|copilot-instructions)\.md$|\.agent\.md$|^(?:agent|projects)\.json$|^agents\.ya?ml$/i
const reference=/(?:^|\/)(?:documents|references|knowledge)\/[^/]+\.(?:txt|md)$|(?:^|\/)memory\.md$/i
const fileSize=1_000_000
const projectSize=4_000_000
const sourceLimit=64
// Room left in one page or instruction text for the line that says it was cut.
const pageSize=49_000
const mostParts=10

// What to do about each thing that stays behind.
export const remedies={
  'Hidden or sensitive file name':'Rename it, or add what you need by hand after checking it holds no key.',
  'Unsupported format':'Save what matters as a .md or .txt file and import again.',
  'Empty file':'Nothing to do.',
  'Over the size or file limit':'Split it into smaller files, or add it as a page later.',
  'Only the first part of this skill came along':'Add the rest to the skill, or as a page, after hiring.',
  'Missing instructions':'Add instructions to it and import again.',
  'More than 20 records of one kind':'Import the rest in a second go.',
  'Missing or unsupported attachment':'Add it as a page or a file after hiring.',
  'Unreadable file or unsupported structure':'Save it as plain UTF-8 text and import again.',
  'Unclear which agent owns the file':'Import that agent by itself with its files.',
  'More pages than one agent can take':'Add it as a page after hiring.'
}

function check(ok,message){
  if(!ok)throw new ValidationError(message)
}
function plain(data){
  return typeof data==='string'?data.trim():''
}
// Characters that are not drawn but that a model reads: tag characters, direction marks and zero
// width characters. Kept are the flag and joined emoji, and the joiners that scripts are written with.
const unseen=/(\u{1F3F4}[\u{E0030}-\u{E0039}\u{E0061}-\u{E007A}]{2,7}\u{E007F}|(?<=[\p{Extended_Pictographic}\p{Emoji_Modifier}\uFE0F])\u200D(?=\p{Extended_Pictographic})|(?<=[\u0600-\u08FF\u0900-\u0DFF\u1000-\u109F\u1780-\u17FF])[\u200C\u200D])|[\u{E0000}-\u{E007F}\u061C\u180E\u200B-\u200F\u202A-\u202E\u2060-\u2064\u2066-\u206F\uFEFF]/gu
/** The text without them. `report.hidden` counts what was taken out, for the review to say. */
export function unhide(text,report){
  return text.replace(unseen,(found,kept)=>{
    if(kept)return kept
    if(report)report.hidden=(report.hidden||0)+1
    return ''
  })
}
export const hiddenNote=count=>count===1?'1 hidden character was removed. You cannot see it, but a model would read it.':
  count+' hidden characters were removed. You cannot see them, but a model would read them.'
export function clean(data){
  let block=false
  const text=unhide(plain(data).replace(/\r\n?/g,'\n'))
  check(!/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/.test(text),'This file contains binary data. Select plain UTF-8 text.')
  return text.split('\n').flatMap(line=>{
    if(block){
      if(/-----END [\w ]*PRIVATE KEY-----/i.test(line))block=false
      return []
    }
    if(/-----BEGIN [\w ]*PRIVATE KEY-----/i.test(line))block=true
    return sensitiveLine.test(line)?[redacted]:[line]
  }).join('\n')
}
export function safePath(path){
  return validPath(path)&&!sensitivePath.test(path)&&
    !path.split('/').some(p=>p.startsWith('.')&&!['.claude','.github','.openclaw','.hermes'].includes(p))
}
function omit(report,reason,name,count=1){
  report.omitted+=count
  report.reasons[reason]=(report.reasons[reason]||0)+count
  report.left.push({name:name||'An entry',reason})
}
function parts(text){
  const found=[]
  for(let rest=text;rest;){
    let cut=rest.length>pageSize?rest.lastIndexOf('\n',pageSize):rest.length
    if(cut<pageSize/2)cut=Math.min(rest.length,pageSize)
    found.push(rest.slice(0,cut))
    rest=rest.slice(cut).replace(/^\n/,'')
  }
  return found
}
export function inspect(text){
  return text.split('\n').flatMap((line,i)=>review.test(line)?[i+1]:[])
}
export function reviewLines(role){
  return ['name','title','purpose','instructions','rules'].flatMap(key=>{
    const text=role[key]||''
    const lines=text.split('\n')
    return inspect(text).map(i=>[key,i,lines[i-1]])
  })
}
export function hasSensitive(text){
  return clean(text)!==unhide(plain(text).replace(/\r\n?/g,'\n'))
}
function role(origin,data){
  const whole=clean(data.instructions)
  check(whole,'Add some instructions first.')
  const [first,...rest]=parts(whole)
  const instructions=rest.length?
    'Shortened: the rest of these instructions is in your private pages named "Instructions, part 2" onwards.\n'+first:first
  const name=clean(data.name||'Imported agent').slice(0,64)
  const extras=rest.slice(0,mostParts-1).map((text,i)=>note1('page','Instructions, part '+(i+2)+' of '+(rest.length+1),text))
  return {
    origin,name,title:clean(data.title).slice(0,90),face:plain(data.face)||'star',
    purpose:clean(data.purpose||instructions.split('\n')[0]||name).slice(0,1800),
    instructions,rules:clean(data.rules).slice(0,10000),extras,used:[]
  }
}
function note1(kind,name,text){
  return {kind,name:clean(name).slice(0,80)||'Reference',text,lines:inspect(text)}
}
// A long text becomes numbered pages. A skill stays one piece and says when it was cut.
function notes(kind,name,text,more={}){
  const body=clean(text)
  check(body,'This attachment has no text.')
  if(body.length<=50000)return [{...note1(kind,name,body),...more}]
  const all=parts(body)
  if(kind==='skill')
    return [{...note1(kind,name,'Shortened: only the first part of this skill came along.\n'+all[0]),...more}]
  const kept=all.slice(0,mostParts)
  return kept.map((piece,i)=>{
    const head=i||all.length<=mostParts?'':
      'Shortened: only the first '+mostParts+' of '+all.length+' parts of this text came along.\n'
    return note1(kind,clean(name).slice(0,60)+' ('+(i+1)+' of '+kept.length+')',head+piece)
  })
}
export function pasted(text,name='Imported agent'){
  const report={roles:[],omitted:0,reasons:{},left:[],warnings:[],team:false,hidden:0}
  report.roles=[role('Instructions',{name:unhide(plain(name),report),instructions:unhide(plain(text),report)})]
  return report
}

// The supported subset of front matter and crew files is deliberately small.
// No tags, object constructors, variable substitution or command definitions.
function unquote(s){
  return s.trim().replace(/^(["'])(.*)\1$/,'$2')
}
function scalarRows(text){
  const fields=Object.create(null)
  let block=''
  for(const line of text.split('\n')){
    const pair=line.match(/^([A-Za-z_][\w-]*)\s*:\s*(.*)$/)
    if(pair){
      const [,key,value]=pair
      block=/^[>|][-+]?$/.test(value)?key:''
      fields[key]=block?'':unquote(value)
    }else if(block&&/^\s/.test(line))fields[block]+=(fields[block]?'\n':'')+line.trim()
  }
  return fields
}
function frontMatter(path,content){
  const text=content.replace(/\r\n?/g,'\n').trim()
  const front=text.match(/^---\n([\s\S]*?)\n---(?:\n|$)/)
  const meta=front?scalarRows(front[1]):{}
  const body=text.slice(front?.[0].length||0).trim()
  const heading=body.match(/^#\s+(.+)$/m)?.[1]
  const filename=path.split('/').pop()
  const stem=filename.replace(/(?:\.agent)?\.\w+$/,'')
  const origin=/^skill\.md$/i.test(filename)?'Skill':
    /copilot-instructions\.md$|\.agent\.md$/i.test(path)?'Copilot':'Markdown'
  const name=meta.name||heading||(/^(?:agents?|soul|skill)$/i.test(stem)?'Imported agent':stem)
  const used=plain(meta.tools).split(/[,\[\]]/).map(unquote).filter(Boolean)
  return {origin,name,meta,body,used}
}
function agentFrom({origin,name,meta,body,used}){
  return {...role(origin,{name,purpose:meta.description,instructions:body}),model:clean(meta.model).slice(0,80),used}
}
// A skill is made from the whole text. It never gets the numbered pages an agent's instructions get.
function skillNote({name,meta,body,used},path){
  const folder=path.split('/').at(-2)
  return notes('skill',name==='Imported agent'&&folder?folder:name,body,
    {when:clean(meta.description).slice(0,300),tools:used.filter(t=>shareable.includes(t))})[0]
}
function addSkill(into,report,item,path){
  into.push(skillNote(item,path))
  if(clean(item.body).length>50000)omit(report,'Only the first part of this skill came along',path)
}
/** One Markdown file as a skill to review. */
export function readSkill(path,content){
  check(safePath(path),'Use skill instructions without sensitive files.')
  const report={hidden:0}
  const item=frontMatter(path,unhide(content,report))
  const {name,text,when,tools}=skillNote(item,path)
  return {name,instructions:text,tools,when:when||clean(item.body.split('\n')[0]).slice(0,300),hidden:report.hidden}
}
function crewRows(text){
  const roles=[]
  const blocks=text.replace(/\r\n?/g,'\n').split(/^(?=[\w-]+:\s*(?:#.*)?$)/m)
  for(const block of blocks){
    const [key,...body]=block.split('\n')
    if(!/^[\w-]+:/.test(key))continue
    const indent=body.find(line=>line.trim()&&!line.trim().startsWith('#'))?.match(/^ +/)?.[0].length
    if(!indent)continue
    const data=scalarRows(body.map(line=>line.slice(indent)).join('\n'))
    if(!data.role||!data.goal)continue
    roles.push(role('Crew role',{name:data.role,title:data.role,purpose:data.goal,
      instructions:[data.goal,data.backstory].filter(Boolean).join('\n\n')}))
  }
  check(roles.length,'Use an agents.yaml with named entries containing role and goal.')
  return roles
}
function addPlan(entry,item,report){
  if(!item||!['Daily','Weekdays','Monthly','Hourly'].includes(item.frequency)||
     !plain(item.name)||!plain(item.prompt)||!plain(item.zone)||!/^([01]\d|2[0-3]):[0-5]\d$/.test(item.at)){
    report.warnings.push('A schedule did not have a supported recurrence, time, time zone or prompt.')
    return
  }
  const plan={name:clean(item.name).slice(0,120),prompt:clean(item.prompt),zone:clean(item.zone).slice(0,80),
    at:item.at,frequency:item.frequency,days:Array.isArray(item.days)?item.days.filter(Number.isInteger).slice(0,7):[]}
  for(const key of ['endHour','interval','monthDay'])if(Number.isInteger(item[key]))plan[key]=item[key]
  entry.extras.push({kind:'schedule',name:plan.name,text:plan.prompt,lines:inspect(plan.prompt),plan})
}
function jsonRoles(path,text,report){
  let raw
  // Written as escapes, they are only there once the file is parsed.
  try{raw=JSON.parse(text,(_,value)=>typeof value==='string'?unhide(value,report):value)}catch{throw new ValidationError('This file is not valid JSON.')}
  const projects=Array.isArray(raw)?raw:raw?.projects
  const claude=Array.isArray(projects)
  const data=claude?projects:[raw]
  const roles=[]
  check(data.length<=500,'Choose a smaller project export.')
  for(const spec of data){
    if(!spec||typeof spec!=='object')continue
    if(spec.mapping||spec.conversations||spec.chat_messages||/conversations\.json$/i.test(path)){
      report.history=true
      continue
    }
    const instructions=plain(spec.instructions)||plain(spec.prompt_template)||plain(spec.system_prompt)||
      (!claude&&plain(spec.purpose))
    if(!instructions){
      omit(report,'Missing instructions',plain(spec.name))
      continue
    }
    const next=role(claude?'Claude project':'Agent JSON',{name:plain(spec.name),title:spec.title,instructions,
      purpose:plain(spec.purpose)||plain(spec.description),face:spec.face,rules:spec.rules})
    if(plain(spec.model))next.model=clean(spec.model).slice(0,80)
    next.used=['tools','actions','servers','apps','connections'].flatMap(key=>Array.isArray(spec[key])?spec[key]:[])
      .map(item=>plain(item)||plain(item?.name)).filter(Boolean).slice(0,100)
    // A copy shared from Mercury says who made it and what the agent had.
    if(spec.madeBy){
      next.madeBy=clean(spec.madeBy).slice(0,80)
      next.wants=(Array.isArray(spec.tools)?spec.tools:[]).filter(t=>shareable.includes(t))
    }else if(spec.tools||spec.actions||spec.servers||spec.permissions)
      report.warnings.push('This file lists tools or permissions. None are switched on by the import.')
    for(const kind of ['docs','files','skills','schedules']){
      if(!Array.isArray(spec[kind]))continue
      if(spec[kind].length>20)omit(report,'More than 20 records of one kind',kind,spec[kind].length-20)
      for(const item of spec[kind].slice(0,20)){
        if(kind==='schedules'){addPlan(next,item,report);continue}
        const name=plain(item?.name)||plain(item?.file_name)
        const body=plain(item?.content)||plain(item?.text)||plain(item?.instructions)
        // A skill's name is a title, not a file: only documents and files are held to file names.
        if(!body||!name||kind!=='skills'&&(!safePath(name)||!/\.(?:md|txt)$/i.test(name))){
          omit(report,'Missing or unsupported attachment',name)
          continue
        }
        const more=kind==='skills'?{when:clean(item.when).slice(0,300),
          tools:(Array.isArray(item.tools)?item.tools:[]).filter(t=>shareable.includes(t))}:{}
        next.extras.push(...notes(kind==='skills'?'skill':'page',kind==='skills'?name:name.split('/').pop(),body,more))
      }
    }
    roles.push(next)
  }
  return roles
}
// Abilities a shared copy may ask for. Changing files on this Mac is never one of them.
export const shareable=['Brain','Attachments','Artifacts','Drafts','Memory','Delegation','Browser']

/** Listed apps the source declared, or names in its instructions. The person can untick each. */
export function usedApps(role,names){
  const declared=new Set((role.used||[]).map(v=>v.toLowerCase().replace(/^mcp__/,'').split(/__|[.:]/)[0]))
  return names.filter(name=>{
    if(declared.has(name.toLowerCase()))return true
    // Not at the start of a line or sentence, where many app names are ordinary words.
    const word=name.replace(/[.*+?^${}()|[\]\\]/g,'\\$&')
    return new RegExp('[^.!?\\n\\s#*-][ \\t]+'+word+'(?![\\w-])').test(role.instructions)
  }).slice(0,12)
}

// The folder or backup of a personal assistant: its persona, instructions, memory and other notes.
const persona=/^(?:soul|identity|persona)\.md$/i
const leading=['soul.md','identity.md','persona.md','agents.md','agent.md','instructions.md','tools.md','heartbeat.md']
async function assistant(entries,report,title){
  const texts=[],extras=[],held=[]
  let bytes=0
  for(const file of entries){
    const {path,size}=file
    const name=path.split('/').pop(),lower=name.toLowerCase()
    if(!safePath(path)){omit(report,'Hidden or sensitive file name',path);continue}
    if(!/\.(?:md|txt)$/i.test(name)){omit(report,'Unsupported format',path);continue}
    if(!size||size>fileSize||bytes+size>6_000_000||held.length>=sourceLimit){
      omit(report,size?'Over the size or file limit':'Empty file',path)
      continue
    }
    bytes+=size
    try{held.push({path,lower,text:unhide(await file.text(fileSize),report)})}
    catch{omit(report,'Unreadable file or unsupported structure',path)}
  }
  held.sort((a,b)=>(leading.indexOf(a.lower)+1||99)-(leading.indexOf(b.lower)+1||99))
  for(const {path,lower,text} of held){
    if(lower==='skill.md'){
      addSkill(extras,report,frontMatter(path,text),path)
    }else if(leading.includes(lower)&&!/(?:^|\/)(?:memory|memories|skills)\//i.test(path))texts.push(text.trim())
    else extras.push(...notes('page',path.split('/').slice(-2).join(' · '),text))
  }
  const whole=texts.filter(Boolean).join('\n\n')
  const named=whole.match(/^[-*\s]*\**name\**\s*:\s*\**\s*(.+?)\**$/im)?.[1]
  const folder=entries[0]?.path.includes('/')?entries[0].path.split('/')[0].replace(/^\./,''):title
  const made=role('Assistant folder',{name:named||folder||'Imported assistant',instructions:whole,
    purpose:'Continues the work of your earlier assistant.'})
  made.extras.push(...extras)
  report.roles=[made]
}

function filesFrom(files) {
  return Array.from(files,file=>({
    path:file.webkitRelativePath||file.name,
    size:file.size,
    async text(max){
      check(file.size<=max,'Choose a smaller file.')
      return new TextDecoder('utf-8',{fatal:true}).decode(await file.arrayBuffer())
    }
  }))
}
// An assistant keeps its persona at the top of its folder, or in its workspace. A project that only
// has such a file somewhere inside, or that defines agents of its own, is read agent by agent.
function isAssistant(entries){
  const paths=entries.map(e=>e.path)
  if(paths.some(p=>/(?:^|\/)\.?claude\/agents\/[^/]+\.md$|\.agent\.md$/i.test(p)))return false
  const top=paths[0]?.split('/')[0]+'/'
  const wrapped=paths.every(p=>p.startsWith(top))
  return paths.some(p=>{
    const inside=(wrapped?p.slice(top.length):p).replace(/^(?:\.(?:openclaw|hermes)\/)?(?:workspace\/)?/i,'')
    return persona.test(inside)&&safePath(p)
  })
}
export async function readAgents(files,folder=false){
  const zip=!folder&&files.length===1&&/\.zip$/i.test(files[0].name)
  if(zip)check(safePath(files[0].name),'Do not import a credential or sign-in archive.')
  const entries=zip?await directory(files[0]):filesFrom(files)
  const single=!folder&&!zip&&entries.length===1
  const report={roles:[],team:false,warnings:[],omitted:0,reasons:{},left:[],history:false,hidden:0}
  if(!single&&isAssistant(entries)){
    await assistant(entries,report,folder?'':files[0].name.replace(/\.zip$/i,''))
    return fit(report)
  }
  const extras=[],skills=[]
  let bytes=0,read=0
  for(const file of entries){
    const {path,size}=file
    const name=path.split('/').pop()
    if(!safePath(path)){omit(report,'Hidden or sensitive file name',path);continue}
    if(/^conversations\.json$/i.test(name)){report.history=true;continue}
    const doc=!single&&reference.test(path)
    const project=/^projects\.json$/i.test(name)
    const limit=project?projectSize:fileSize
    const supported=allowedFile.test(name)||/\/\.?claude\/agents\/[^/]+\.md$/i.test('/'+path)||
      (single&&/\.(?:md|txt|json)$/i.test(name))
    if((!supported&&!doc)||!size||size>limit||bytes+size>6_000_000||read>=sourceLimit){
      omit(report,!supported&&!doc?'Unsupported format':!size?'Empty file':'Over the size or file limit',path)
      continue
    }
    bytes+=size
    read++
    try{
      const content=unhide(await file.text(limit),report)
      if(doc){
        extras.push(...notes('page',name,content))
      }else if(/\.json$/i.test(name)){
        report.roles.push(...jsonRoles(path,content,report))
      }else if(/\.ya?ml$/i.test(name)){
        report.roles.push(...crewRows(content))
        report.team=true
        report.warnings.push('Only role, goal and backstory are read. Python, tasks and tools are omitted.')
      }else{
        const item=frontMatter(path,content)
        const made=agentFrom(item)
        if(item.origin==='Skill')skills.push({item,made,path})
        else report.roles.push(made)
      }
    }catch(error){
      if(single||entries.length===1)throw error
      omit(report,'Unreadable file or unsupported structure',path)
    }
  }
  if(!report.roles.length)report.roles=skills.map(skill=>skill.made)
  else for(const {item,path} of skills)addSkill(extras,report,item,path)
  check(report.roles.length<=50,'Select up to 50 agents or projects at a time.')
  if(report.roles.length===1)report.roles[0].extras.push(...extras)
  else if(extras.length){
    for(const extra of extras)omit(report,'Unclear which agent owns the file',extra.name)
  }
  if(!report.roles.length&&!report.history)throw new ValidationError('No supported agent found. Choose an instruction file, a skill or a project without credentials.')
  return fit(report)
}
function fit(report){
  for(const made of report.roles){
    const over=made.extras.filter(e=>e.kind!=='schedule').slice(40)
    for(const extra of over)omit(report,'More pages than one agent can take',extra.name)
    made.extras=made.extras.filter(e=>!over.includes(e))
  }
  report.warnings=[...new Set(report.warnings)]
  return report
}
