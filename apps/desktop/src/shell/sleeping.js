// A run that waits for a time or an event, with a way to wake it or stop it.
import {action,get,mine} from './state.js'
import {on,h,button,rev,date,clock} from './ui.js'

export function sleepText(job){
  const {on:wait,until}=job.sleep
  const at=date(until,{month:'short',day:'numeric'})+' at '+clock(until)
  return wait==='date'?'Sleeps until '+at:job.question+'. At the latest until '+at
}
export const sleepCard=job=>`<div class="setup-card request" data-sleep="${job.id}"><p>${h(sleepText(job))}</p>
  <small>It keeps what it knows, holds no place in the queue and does not keep this Mac awake.</small>
  ${mine(job)?`<div class="flex end">${button('Stop','stop',job.id,'quiet')}${button('Wake now','wake-run',job.id,'btn')}</div>`:''}</div>`
on('wake-run',id=>action('job.wake',rev(get(id))))
