// The private address a calendar app on this Mac can subscribe to.
import {action,all,mine} from './state.js'
import {$,on,h,button,dialog,field,toast,confirmAction,date} from './ui.js'
import {setting} from './settings-ui.js'

const about='A private address with the names and times of the next 60 days. Only calendar apps on this Mac can read it, while Mercury is open.'
export function calendarLinkSetting(){
  const link=all('calendarLink').find(mine)
  return setting('Subscribe from a calendar app',about+(link?' On since '+date(link.made)+'. The address was shown once. Reset it to get a new one.':''),
    link?`<div class="flex">${button('Reset address','calendar-reset','','quiet')}${button('Turn off','calendar-off','','quiet')}</div>`:
      button('Create address','calendar-new','','quiet'))
}
async function show(){
  const {path}=await action('calendar.link',{})
  const address=location.origin+path
  dialog('Calendar address',`<p>${h(about)} It is shown only now.</p>
    ${field('address','Address',address,'readonly')}
    <p class="dialog-hint">In your calendar app, add a calendar by its address and paste this.</p>
    <footer class="form-end">${button('Close','dismiss','','quiet')}${button('Copy','calendar-copy','','primary')}</footer>`,{form:false})
}
on('calendar-new',show)
on('calendar-reset',()=>confirmAction('Reset the calendar address?','Calendars that use the old address stop updating.','Reset',show,true))
on('calendar-off',()=>action('calendar.off',{}))
on('calendar-copy',async()=>{
  await navigator.clipboard.writeText($('#dialog [name=address]').value)
  toast('Copied')
})
