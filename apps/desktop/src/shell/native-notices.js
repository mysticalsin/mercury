// Banners of the Mac app. The page has no notification class there, so this one
// stands in for it and notifications.js keeps deciding what may appear and when.
import * as mac from '../native.ts'

const shown=new Map()

class Banner {
  static permission='default'
  static requestPermission() { return access(true) }
  constructor(title,{body='',tag=crypto.randomUUID()}={}) {
    this.tag=tag
    shown.set(tag,this)
    mac.notify({id:tag,title,body}).catch(()=>this.onerror?.())
  }
  close() {
    if(shown.get(this.tag)!==this)return
    shown.delete(this.tag)
    mac.withdraw(this.tag).catch(()=>{})
    this.onclose?.()
  }
}

/** Reads the permission, or asks for it. Returns `granted`, `denied` or `default`. */
export async function access(ask=false) {
  const state=ask?await mac.askPermission('notifications'):await mac.permission('notifications')
  return Banner.permission=state===mac.unavailable?'granted':state==='missing'?'default':state
}
/** Runs what a clicked banner was made for. False when this page did not make it. */
export function clicked(id) {
  const banner=shown.get(id)
  banner?.onclick?.()
  return !!banner
}

export const banners=mac.can('notifications')
if(banners) {
  Object.defineProperty(window,'Notification',{value:Banner,configurable:true})
  const read=()=>access().catch(()=>{})
  read()
  // The person may have changed it in System Settings.
  window.addEventListener('focus',read)
}
