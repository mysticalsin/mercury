// A room's board: to do, working, checking, came back, done. One card, one owner.
import {s,all,get,mine,action,openJob,afterDraw,who} from './state.js'
import {$,$$,h,on,button,field,area,select,footer,rev,dialog,dismiss,toast,confirmAction} from './ui.js'

const COLUMNS=[['todo','To do'],['working','Working'],['checking','Checking'],['back','Came back'],['done','Done']]
const PROOFS=[['','What is really made (file or mail), else the written result'],['answer','A written result that another agent reads'],
  ['file','A file that opens'],['page','A web page that reads'],['mail','A mail found in Sent']]

export const cards=room=>all('boardCard').filter(c=>c.room===room&&c.state!=='dropped')
const person=address=>address===s.ws.actor?'You':who(address)
const owner=card=>card.maker?get(card.maker)?.name||'An agent':person(card.person)
const people=room=>[room.owner,...room.members]
const waitsFor=card=>card.state!=='done'&&(card.decide||!card.maker&&['todo','back'].includes(card.state)||
  get(card.job)?.status==='waiting')

// Only what can be counted.
export function counts(list){
  return {finished:list.filter(c=>c.state==='done').length,
    returned:list.reduce((sum,c)=>sum+c.returns,0),
    waiting:list.filter(waitsFor).length}
}

// Somebody else accepts your work. Only your own mail that Mercury found in Sent, on a card nobody
// else could accept, is yours to close.
const alone=(card,room)=>card.person===s.ws.actor&&mine(card)&&mine(room)
const mayAccept=(card,room)=>card.proof&&(card.person!==s.ws.actor||alone(card,room)&&card.proof.kind==='mail')

function buttons(card,room){
  const out=[]
  const boss=mine(card)||mine(room)
  const yours=card.person===s.ws.actor
  if(card.state==='todo'&&card.maker&&!card.plan&&mine(card))out.push(button('Start','card-start',card.id,'btn'))
  // A step of a plan is handed in once the plan has reached it.
  if(['todo','back'].includes(card.state)&&yours&&!(card.plan&&!card.task)&&!(card.decide&&card.returns>=3))
    out.push(button('Hand in','card-hand',card.id,'btn'))
  if(card.decide&&boss){
    if(mayAccept(card,room))out.push(button('Accept','card-accept',card.id,'primary'))
    out.push(button('Send back','card-again',card.id,'btn'))
  }
  if(get(card.job))out.push(button('Open the work','card-open',card.job,'link'))
  if(card.returns&&card.reason)
    out.push(button(mine(room)?'Make the reason a room rule':'Propose the reason as a room rule','card-rule',card.id,'link'))
  if(card.state!=='done'&&boss)out.push(button('Drop','card-drop',card.id,'quiet danger'))
  return out.join('')
}

function ticket(card,room){
  const proof=card.proof
  return `<article class="board-card" data-board-card="${card.id}" aria-label="Card · ${h(card.title)}">
    <strong>${h(card.title)}</strong>
    <small>${h(owner(card))}</small>
    <small>Done when: ${h(card.done)}</small>
    ${proof?`<small>Proof: ${h(proof.name)}${card.checker&&card.state==='done'?' · checked by '+h(person(card.checker)):''}</small>`:''}
    ${card.returns?`<small>Came back ${card.returns} ${card.returns===1?'time':'times'}</small>`:''}
    ${card.reason&&card.state!=='done'?`<p>${h(card.reason)}</p>`:''}
    ${card.decide?`<p class="board-wait">Waiting for a person. ${h(card.why)}</p>`:''}
    ${card.decide&&alone(card,room)&&!mayAccept(card,room)?'<small>You cannot accept your own work, and nobody else here can. Send it back to have it checked again, or drop it.</small>':''}
    <div class="flex wrap">${buttons(card,room)}</div>
  </article>`
}

function board(room){
  const list=cards(room.id)
  const n=counts(list)
  return `<p class="board-counts">Finished ${n.finished} · Returns ${n.returned} · Waiting for a person ${n.waiting}</p>
    ${button('Add a card','card-new',room.id,'btn')}
    <div class="board-columns">${COLUMNS.map(([state,title])=>{
      const here=list.filter(c=>c.state===state)
      return `<section aria-label="${title}"><h3>${title} <small>${here.length}</small></h3>${here.map(c=>ticket(c,room)).join('')||'<small class="muted">Nothing here.</small>'}</section>`
    }).join('')}</div>`
}

function show(id){
  const room=get(id)
  if(!room)return toast('This room is unavailable.',true)
  const html=board(room)
  const box=dialog('Board · '+room.name,`<div class="room-board">${html}</div>`,{form:false,width:980})
  const body=$('.room-board',box)
  body.rendered=html
  body.dataset.room=id
}
on('board',show)

afterDraw(()=>{
  const body=$('#dialog[open] .room-board')
  if(!body)return
  const room=get(body.dataset.room)
  if(!room)return dismiss()
  const html=board(room)
  if(body.rendered===html)return
  const at=body.contains(document.activeElement)?{...document.activeElement.dataset}:null
  const dlg=$('#dialog'),top=dlg.scrollTop
  body.innerHTML=html
  body.rendered=html
  if(at)$$('[data-cmd]',body).find(el=>el.dataset.cmd===at.cmd&&el.dataset.key===at.key)?.focus({preventScroll:true})
  dlg.scrollTop=top
})

on('card-open',id=>{dismiss();openJob(get(id))})
on('card-start',id=>action('card.start',rev(get(id))))
on('card-accept',id=>action('card.decide',{...rev(get(id)),choice:'accept'}))
on('card-drop',id=>{
  const card=get(id)
  confirmAction('Drop this card?',`“${card.title}” leaves the board and cannot be brought back.`,'Drop',async()=>{
    await action('card.decide',{...rev(get(id)),choice:'drop'})
    show(card.room)
    return false
  },true)
})
on('card-rule',async id=>{
  const card=get(id),room=get(card.room),own=mine(room)
  await action('room.rule',{...rev(room),text:card.reason.slice(0,1000)})
  toast(own?'Added to the room rules.':'Sent to the room owner.')
})

on('card-new',id=>{
  const room=get(id)
  const who=[...room.agents.map(a=>[a,get(a)?.name||'An agent']),...people(room).map(p=>[p,person(p)])]
  dialog('Add a card',`${field('title','Task','','required autofocus maxlength="180"')}
    ${area('done','It is done when','','required rows="2" maxlength="600"')}
    ${select('who','Owner',who,who[0]?.[0])}
    ${select('proof','What shows that it is done',PROOFS,'')}
    ${field('address','Page address, if a page shows it','','type="url" maxlength="2000"')}
    ${footer('Add card')}`,{
    submit:async data=>{
      await action('card.add',{...rev(get(id)),...data})
      show(id)
      return false
    }
  })
})

on('card-hand',id=>{
  const card=get(id)
  const mails=all('job').filter(j=>mine(j)&&j.proposal?.tool==='email'&&j.delivery?.state==='sent')
  const files=all('artifact').filter(f=>f.scope==='workspace'||f.room===card.room)
  dialog('Hand in',`<h3>${h(card.title)}</h3><p class="dialog-hint">Done when: ${h(card.done)}. ${card.plan?'This step is yours: it is done when you hand it in.':'Another agent of the room reads what you hand in.'}</p>
    ${area('note','What you did','','required autofocus rows="4" maxlength="4000"')}
    ${files.length?select('file','File that shows it (optional)',[['','No file'],...files.map(f=>[f.id,f.name])],''):''}
    ${mails.length?select('mail','Sent mail that shows it (optional)',[['','No mail'],...mails.map(m=>[m.id,m.proposal.name])],''):''}
    ${field('address','Page address that shows it (optional)','','type="url" maxlength="2000"')}
    ${footer('Hand in','Back')}`,{
    submit:async data=>{
      await action('card.hand-in',{...rev(get(id)),...data})
      show(card.room)
      return false
    }
  })
})

on('card-again',id=>{
  const card=get(id)
  dialog('Send back',`<h3>${h(card.title)}</h3>
    ${area('note','What should be different (optional)','','autofocus rows="3" maxlength="1000"')}
    ${footer('Send back','Back')}`,{
    submit:async data=>{
      await action('card.decide',{...rev(get(id)),choice:'again',...data})
      show(card.room)
      return false
    }
  })
})
