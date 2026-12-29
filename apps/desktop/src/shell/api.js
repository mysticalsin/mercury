import {askOnce,allowing} from '../mercury/ask.ts'
import {prove,refused} from '../proof.ts'
import {learn,toSignIn} from '../place.ts'
let instance,sessionEpoch
export class ApiError extends Error {
  constructor(message, status=0) { super(message); this.status = status }
}
function activeTenantHeader() {
  try {
    const tid = sessionStorage.getItem('mercury:active-tenant')
    return tid && tid !== 'tnt_local' ? tid : ''
  } catch {
    return ''
  }
}
async function request(path, method, data, nonce, allowed, proved) {
  const init = {method, headers:{'X-Mercury':'local',...(allowed?allowing(allowed):{})}}
  const activeTid = activeTenantHeader()
  if (activeTid) init.headers['X-Tenant-Id']=activeTid
  if (sessionEpoch!==undefined) init.headers['X-Session-Epoch']=String(sessionEpoch)
  if (instance) init.headers['X-Account-Instance']=instance
  if (nonce) init.headers['X-Request-Id'] = nonce
  if (data !== undefined) {
    if (data instanceof FormData) init.body=data
    else { init.headers['Content-Type']='application/json'; init.body=JSON.stringify(data) }
  }
  let response
  try { response=await fetch('/api/'+path, init) }
  catch { throw new ApiError('Offline. Check that Mercury is running and try again.') }
  let result
  try { result=await response.json() }
  catch { throw new ApiError('Mercury sent an answer this window could not read.',response.status) }
  if(response.status===401&&result.signIn)toSignIn()
  if(response.status===410)window.dispatchEvent(new CustomEvent('account-closed',{
    detail:response.headers.get('X-Session-Ended')==='signed-out'
  }))
  if(response.status===403&&result.proof&&!proved){
    if(await prove(result.proof))return request(path,method,data,nonce,allowed,true)
    throw new ApiError(refused,response.status)
  }
  if(response.status===403&&result.ask&&!allowed&&await askOnce(result.detail))return request(path,method,data,nonce,result.ask,proved)
  // A disk that is all but full is said once, at the top, until a change goes through again.
  // An action that has nothing to say answers with null.
  if(result?.full)diskBanner(result.detail)
  else if(response.ok&&data!==undefined)diskBanner('')
  if (!response.ok) throw new ApiError(result.detail || 'Couldn’t finish that action.',response.status)
  if(path==='session'){
    learn(result)
    instance=result.user.instance
    sessionEpoch=result.local.epoch
  }
  return result
}
export function api(path, data, nonce, allowed, proved) {
  return request(path, data !== undefined ? 'POST' : 'GET', data, nonce, allowed, proved)
}
export function del(path, nonce) {
  return request(path, 'DELETE', undefined, nonce)
}
function diskBanner(words){
  if(!globalThis.document?.body)return
  let bar=document.getElementById('disk-full')
  if(!words)return bar?.remove()
  if(!bar){
    bar=document.createElement('p')
    bar.id='disk-full'
    bar.className='disk-full'
    bar.setAttribute('role','alert')
    document.body.prepend(bar)
  }
  bar.textContent=words
}
export const root = wid=>'w/'+wid
export const resource = (wid,key,fmt='original',inline=true)=>
  `/api/w/${wid}/files/${key}?fmt=${fmt}&inline=${inline}`
export function upload(wid,file,params) {
  const form = new FormData()
  // A directory selection can otherwise send the relative path as the multipart name.
  form.append('file',file,file.name)
  form.append('metadata',JSON.stringify(params))
  return api(root(wid)+'/upload',form)
}
export function download(name, content, type='text/plain') {
  const link=document.createElement('a')
  link.href=URL.createObjectURL(new Blob([content],{type}))
  link.download=name
  link.click()
  setTimeout(()=>URL.revokeObjectURL(link.href),5000)
}
