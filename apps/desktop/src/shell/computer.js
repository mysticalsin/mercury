// An agent's commands on this computer, an approved action that still waits, and the scripts that
// were allowed every time.
import {s,all,action,get,mine} from './state.js'
import {date} from './time.js'
import {on,h,button} from './ui.js'
import {setting} from './settings-ui.js'

const ended={finished:'Finished',failed:'Ended with an error',stopped:'Stopped','timed out':'Stopped after 60 minutes',
  lost:'Left running. Mercury can no longer see or stop it.'}

export function waitingToGo(j) {
  if(!j.sendAt || !['queued','running'].includes(j.status) || !mine(j))return ''
  return `<div class="flex wrap" role="status"><span>Approved. It happens in 5 seconds, and nothing has happened yet.</span>
    ${button('Undo','undo-send',j.id,'btn')}</div>`
}

function commandCard(c) {
  const running=c.status==='running'
  const state=!running?ended[c.status]||c.status:
    c.left?'Running. It goes on after Mercury quits, and then Mercury can no longer stop it.':
      'Running. It stops after 60 minutes, or when Mercury quits.'
  return `<section class="stack" aria-label="Command ${h(c.command)}">
    <pre tabindex="0" dir="auto">${h(c.command)}</pre>
    <small>${h(c.folder)}</small><p role="status">${h(state)}</p>
    ${c.output?`<pre tabindex="0" dir="auto" aria-label="Last output">${h(c.output)}</pre>`:''}
    ${running?`<div class="flex end wrap">${c.left?'':button('Leave running','leave-command',c.id,'btn')}
      ${button('Stop','stop-command',c.id,'btn')}</div>`:''}
  </section>`
}

// Documents and pictures. Source code and build files stay where they are.
const KEPT=/\.(md|markdown|txt|csv|tsv|html?|rtf|svg)$/i

function changeCard(c) {
  return `<div class="flex wrap" role="status"><span>${c.status==='done'?'Changed':'Put back'} <code dir="auto">${h(c.target)}</code></span>
    ${c.status==='done'?button('Undo change','undo-change',c.id,'btn'):''}
    ${c.status!=='done'||!KEPT.test(c.target)?'':get(c.kept)?button('Open in Files','preview',c.kept,'btn'):button('Keep in Files','keep-change',c.id,'btn')}</div>`
}

export const commandCards=j=>all('command').filter(c=>c.job===j.id && mine(c)).map(commandCard).join('')+
  all('change').filter(c=>c.job===j.id && c.status!=='writing' && mine(c)).map(changeCard).join('')

// A standing yes for a connected app, with who it is for, where it holds and when it was given.
const allowedChanges=()=>all('allowance').filter(a=>a.app && a.owner===s.ws.actor).map(a=>
  setting(a.label,`${get(a.agent)?.name||'A former agent'} · ${a.lasts==='chat'?'one chat':'all your chats'} · since ${date(a.created,{month:'short',day:'numeric',year:'numeric'})}`,
    button('Remove','forget-allowance',a.id,'quiet'))).join('')

export function allowedScripts() {
  return allowedChanges()+all('allowance').filter(a=>a.lasts==='always' && a.owner===s.ws.actor).map(a=>
    setting(a.label,`Saved for a script in ${a.folder}. This version of Mercury does not run commands, so it does nothing.`,
      button('Remove','forget-allowance',a.id,'quiet'))).join('')
}

on('undo-send',id=>action('job.undo',{id}))
on('undo-change',id=>action('change.undo',{id}))
on('keep-change',id=>action('change.keep',{id}))
on('stop-command',id=>action('command.stop',{id}))
on('leave-command',id=>action('command.leave',{id}))
on('forget-allowance',id=>action('allowance.remove',{id}))
