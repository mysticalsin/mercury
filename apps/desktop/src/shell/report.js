// Report a problem: one file that the person saves and sends themselves. Mercury sends nothing.
import {api,download} from './api.js'
import {s,all,current,get,mainThread} from './state.js'
import {$,area,button,checkbox,dialog,footer,h,on,select,toast} from './ui.js'
import {ValidationError} from './validation.js'

const kinds=['Something is broken','An idea','A question']
const types=['image/png','image/jpeg','image/webp','image/gif']
const MOST=8, LARGEST=10*1024*1024

const stamp=at=>new Date(at).toISOString().replace('T',' ').slice(0,16)+' UTC'
function failedRuns(){
  return all('job').filter(j=>j.status==='failed').slice(-10)
    .map(j=>[stamp(j.updated||j.created),j.agentName,j.model].filter(Boolean).join(' · '))
}
function openChat(){
  if(s.page!=='agents'&&s.page!=='rooms')return []
  const target=current()
  const thread=get(s.sub)||target&&mainThread(target.id)
  return all('job').filter(j=>thread&&j.thread===thread.id&&!j.locked).slice(-5)
    .flatMap(j=>(j.steps||[]).map(step=>[stamp(step.at),step.tool,step.text].filter(Boolean).join(' · ')))
}
/** The technical details that can be listed now. Each one can be left out. */
function details(facts){
  return [
    ['version','Mercury and system version',facts?['Mercury '+facts.version,facts.system].filter(Boolean):[],true],
    ['errors','The last errors Mercury logged',facts?.errors||[],true],
    ['runs','Failed runs, without their text',failedRuns(),true],
    ['steps','The steps of the open chat',openChat(),false]
  ].filter(([,,lines])=>lines.length)
}
const read=file=>new Promise((resolve,reject)=>{
  const reader=new FileReader()
  reader.onload=()=>resolve(reader.result)
  reader.onerror=()=>reject(new ValidationError('That picture couldn’t be read.'))
  reader.readAsDataURL(file)
})
export function report({kind,text,pictures,parts,at=Date.now()}){
  return `<!doctype html><meta charset="utf-8"><title>${h(kind)}</title>
<style>body{font:15px/1.5 -apple-system,sans-serif;max-width:720px;margin:40px auto;padding:0 20px}pre{white-space:pre-wrap;overflow-wrap:anywhere}img{max-width:100%;border:1px solid #ccc}</style>
<h1>${h(kind)}</h1><p>${h(stamp(at))}</p><pre>${h(text)}</pre>
${pictures.map(p=>`<h2>${h(p.name)}</h2><img src="${h(p.data)}" alt="${h(p.name)}">`).join('\n')}
${parts.map(([,title,lines])=>`<h2>${h(title)}</h2><pre>${h(lines.join('\n'))}</pre>`).join('\n')}
`
}
on('support',async ()=>{
  // A report can be written while the server is away. Then there is less to attach.
  let facts=null
  try{facts=await api('diagnostics')}catch{}
  const listed=details(typeof facts?.version==='string'?facts:null)
  const pictures=[]
  const form=dialog('Report a problem',`<p class="dialog-hint">Mercury sends nothing. You save one file and send it to whoever helps you.</p>
    ${select('kind','What is it?',kinds,kinds[0])}
    ${area('text','Tell what happened, or what you have in mind','','required rows="5" autofocus')}
    <label class="field">Screenshots (paste, drop or choose)<input type="file" name="pictures" accept="${types.join(',')}" multiple></label>
    <ul class="report-pictures" aria-label="Screenshots"></ul>
    ${listed.length?`<fieldset class="stack"><legend>Technical details to include</legend>${listed.map(([key,title,lines,ticked])=>
      `<div>${checkbox(key,h(title),ticked)}<details><summary>Show</summary><pre class="licences">${h(lines.join('\n'))}</pre></details></div>`).join('')}</fieldset>`:''}
    <div class="line"><small class="fill">Log files for whoever helps you</small>${button('Save diagnostics…','diagnostics','','quiet')}</div>
    ${footer('Save report')}`,{
      width:540,
      submit:({kind,text},box)=>{
        const parts=listed.filter(([key])=>$(`input[name="${key}"]`,box)?.checked)
        download('mercury-report.html',report({kind,text,pictures,parts}),'text/html')
        toast('Report saved. Mercury sent nothing.')
      }
    })
  const list=$('.report-pictures',form)
  const show=()=>{
    list.innerHTML=pictures.map((p,i)=>`<li class="line"><span class="fill">${h(p.name)}</span>
      <button type="button" class="quiet" data-picture="${i}" aria-label="Remove ${h(p.name)}">Remove</button></li>`).join('')
  }
  async function add(files){
    for(const file of [...files]){
      if(!types.includes(file.type)||file.size>LARGEST){
        toast('Use PNG, JPEG, WebP or GIF pictures up to 10 MB.',true)
        continue
      }
      const data=await read(file)
      if(pictures.length>=MOST){toast('A report holds up to '+MOST+' pictures.',true);break}
      pictures.push({name:file.name||'Pasted picture '+(pictures.length+1),data})
    }
    show()
  }
  list.onclick=event=>{
    const picked=event.target.closest('[data-picture]')
    if(picked){pictures.splice(Number(picked.dataset.picture),1);show()}
  }
  $('input[type=file]',form).onchange=event=>{
    add(event.target.files)
    event.target.value=''
  }
  form.onpaste=event=>{
    const files=event.clipboardData?.files
    if(files?.length){event.preventDefault();event.stopPropagation();add(files)}
  }
  // Pictures dropped here are for the report, not for the page behind it.
  form.ondragover=event=>{event.preventDefault();event.stopPropagation()}
  form.ondrop=event=>{
    event.preventDefault()
    event.stopPropagation()
    add(event.dataTransfer?.files||[])
  }
})
