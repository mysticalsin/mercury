// What the pages before sign-in share. Small on purpose: nothing of the workspace is loaded here.

/** A call to the server's door. A refusal is thrown with the server's own sentence. */
export async function door(path,body){
  const init={headers:{'X-Mercury':'local'}}
  if(body){
    init.method='POST'
    init.headers['Content-Type']='application/json'
    init.body=JSON.stringify(body)
  }
  let answer
  try{answer=await fetch('/api/'+path,init)}
  catch{throw new Error('The server cannot be reached. Check your connection and try again.')}
  const said=await answer.json().catch(()=>({}))
  if(!answer.ok)throw new Error(said.detail||'That did not work. Try again.')
  return said
}

/** The page's colours follow the system, in light and in dark. */
export function followLook(){
  const light=window.matchMedia?.('(prefers-color-scheme: light)')
  const apply=()=>{document.documentElement.dataset.look=light?.matches?'Light':'Graphite'}
  light?.addEventListener?.('change',apply)
  apply()
}

/** A name for this device in the list of devices, such as "Safari on an iPhone". */
export function deviceName(agent=navigator.userAgent){
  const browser=[['Edg','Edge'],['OPR','Opera'],['Firefox|FxiOS','Firefox'],['Chrome|CriOS','Chrome'],['Safari','Safari']]
    .find(([mark])=>new RegExp(mark).test(agent))?.[1]||'A browser'
  const system=[['iPhone','an iPhone'],['iPad','an iPad'],['Android','Android'],['Mac OS X','a Mac'],['Windows','Windows'],['Linux','Linux']]
    .find(([mark])=>agent.includes(mark))?.[1]
  return system?browser+' on '+system:browser
}

/** Signed in: go back to where the person was, else to the start. */
export function enter(){
  let back=''
  try{
    back=sessionStorage.getItem('mercury.back')||''
    sessionStorage.removeItem('mercury.back')
  }catch{}
  location.replace('/'+(back.startsWith('#')?back:''))
}

const escape=value=>String(value??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]))
export const h=escape
export const field=(label,name,attributes,value='')=>
  `<label class="field">${label}<input name="${name}" value="${escape(value)}" ${attributes}></label>`

export function show(html){
  const main=document.querySelector('#door')
  main.innerHTML=`<div class="door"><img src="/mark.svg" alt="" width="40" height="40" class="door-mark">${html}</div>`
  main.querySelector('[autofocus]')?.focus()
  return main
}

/** Sends a form once at a time, and shows what the server said when it refused. */
export function send(form,work){
  const error=form.querySelector('.form-error'),button=form.querySelector('[type=submit]')
  form.addEventListener('submit',async event=>{
    event.preventDefault()
    if(button.disabled)return
    button.disabled=true
    error.hidden=true
    try{await work(Object.fromEntries(new FormData(form)))}
    catch(problem){
      error.textContent=problem.message
      error.hidden=false
      button.disabled=false
      form.querySelector('input[type=password],input[name=code]')?.select()
    }
  })
}
export const failure='<p class="form-error" role="alert" hidden></p>'
