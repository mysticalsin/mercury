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
export async function api(path, data, nonce) {
  const init = {headers:{'X-Mercury':'local'}}
  const activeTid = activeTenantHeader()
  if (activeTid) init.headers['X-Tenant-Id'] = activeTid
  if (sessionEpoch!==undefined) init.headers['X-Session-Epoch']=String(sessionEpoch)
  if (instance) init.headers['X-Account-Instance']=instance
  if (nonce) init.headers['X-Request-Id'] = nonce
  if (data !== undefined) {
    init.method = 'POST'
    if (data instanceof FormData) init.body=data
    else { init.headers['Content-Type']='application/json'; init.body=JSON.stringify(data) }
  }
  let response
  try { response=await fetch('/api/'+path, init) }
  catch { throw new ApiError('Offline. Check the local server and try again.') }
  let result
  try { result=await response.json() }
  catch { throw new ApiError('The local app returned an unreadable response.',response.status) }
  if(response.status===410)window.dispatchEvent(new CustomEvent('account-closed',{
    detail:response.headers.get('X-Session-Ended')==='signed-out'
  }))
  if (!response.ok) throw new ApiError(result.detail || result.error || 'Couldn’t finish that action.',response.status)
  if(path==='session'){
    instance=result.user.instance
    sessionEpoch=result.local.epoch
  }
  return result
}
export async function apiPatch(path, data) {
  const init = {
    method: 'PATCH',
    headers: {'X-Mercury':'local', 'Content-Type':'application/json'},
    body: JSON.stringify(data),
  }
  if (sessionEpoch!==undefined) init.headers['X-Session-Epoch']=String(sessionEpoch)
  if (instance) init.headers['X-Account-Instance']=instance
  let response
  try { response=await fetch('/api/'+path, init) }
  catch { throw new ApiError('Offline. Check the local server and try again.') }
  let result
  try { result=await response.json() }
  catch { throw new ApiError('The local app returned an unreadable response.',response.status) }
  if(response.status===410)window.dispatchEvent(new CustomEvent('account-closed',{
    detail:response.headers.get('X-Session-Ended')==='signed-out'
  }))
  if (!response.ok) throw new ApiError(result.detail || result.error || 'Couldn’t finish that action.',response.status)
  return result
}
export async function apiDelete(path) {
  const init = {method:'DELETE',headers:{'X-Mercury':'local'}}
  if (sessionEpoch!==undefined) init.headers['X-Session-Epoch']=String(sessionEpoch)
  if (instance) init.headers['X-Account-Instance']=instance
  let response
  try { response=await fetch('/api/'+path, init) }
  catch { throw new ApiError('Offline. Check the local server and try again.') }
  let result
  try { result=await response.json() }
  catch { throw new ApiError('The local app returned an unreadable response.',response.status) }
  if(response.status===410)window.dispatchEvent(new CustomEvent('account-closed',{
    detail:response.headers.get('X-Session-Ended')==='signed-out'
  }))
  if (!response.ok) throw new ApiError(result.detail || result.error || 'Couldn’t finish that action.',response.status)
  return result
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
