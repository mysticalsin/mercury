// The one-time link a person on a server joins with, or comes back with after a lost password.
// Mercury sends no mail, so the link is shown to be copied and sent by whoever made it.
import {api} from './api.js'
import {s} from './state.js'
import {$,button,clock,date,dialog,h,on,toast} from './ui.js'

export const until=stamp=>date(stamp)+' at '+clock(stamp)

/** Makes a new link for this address and shows it. Older links of theirs end. */
export async function newLink(address){
  const made=await api('door/people/link',{address,workspace:s.ws.id})
  showLink(address,made)
}
function showLink(address,{link,until:end}){
  dialog('Send this link to '+address,`<p class="dialog-hint">It works once, until ${h(until(end))}. Mercury sends no mail, so send it in a way you trust. Whoever opens it can sign in as ${h(address)}.</p>
    <label class="field">One-time link<input readonly value="${h(link)}" data-link autofocus></label>
    <div class="form-end">${button('Close','dismiss','','quiet')}${button('Copy','copy-link','','primary')}</div>`,{
    form:false,width:520,init:box=>$('[data-link]',box).select()
  })
}
/** Copies what a read-only field holds. Where the browser refuses, the text is selected instead. */
export async function copyField(field){
  try{
    await navigator.clipboard.writeText(field.value)
    toast('Copied')
  }catch{
    field.select()
    toast('Copying is not allowed here. The text is selected, so copy it yourself.',true)
  }
}
on('copy-link',()=>copyField($('#dialog [data-link]')))
on('new-link',address=>newLink(address))
