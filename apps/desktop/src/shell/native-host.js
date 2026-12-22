// The dock, notch and quick-ask windows of the Mac app each load the interface
// as a page of their own. They follow the workspace of the main window and send
// every navigation there. Import this first: other modules read the host once.
import {can,openLink,showMain,view} from '../native.ts'

export const floats=['dock','notch','ask'].includes(view)
/** Mercury has windows for the dock and the notch, so the workspace draws neither. */
export const outside=can('dock')||floats

/** This window draws the notch. A picture-in-picture dock never does. */
export const hasNotch=outside?view==='notch':!window.mercuryCompanion

if(floats) {
  document.documentElement.classList.add('native',view+'-window')
  window.mercuryCompanion=Object.freeze({
    view,workspace:'',agent:'',drafts:new Map(),
    connect(){},changed(){},close(){},
    browse:(_,url)=>openLink(url),
    open:route=>showMain({route})
  })
}
