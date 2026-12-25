// One small form for a task of the Tasks page, opened there and on Today. A field is saved when the
// person leaves it or presses Enter, never while they type.
import {api} from './api.js'
import {$,h,dialog,dismiss,field,select,toast} from './ui.js'

const names=['title','due','assignee','priority']
const priorities=[['low','Low'],['medium','Medium'],['high','High'],['urgent','Urgent']]

export function taskForm(task,saved){
  const kept={title:task.title,due:task.due||'',assignee:task.owner||'',priority:task.priority||'medium'}
  let version=task.version, queue=Promise.resolve()
  const save=name=>{
    const input=form.elements[name], value=input.value.trim(), before=kept[name]
    if(value===before||input.validity.badInput||name==='due'&&value&&value<'1970')return
    kept[name]=value
    // One after the other: each save is made from the version the one before it left.
    queue=queue.then(async()=>{
      const made=await api('tasks',{id:task.id,version,[name]:value})
      version=made.task.version
      saved()
    }).catch(error=>{kept[name]=before;toast(error.message,true)})
  }
  const saveAll=()=>names.forEach(save)
  const form=dialog('Task',`${field('title','Title',kept.title,'maxlength="300" autofocus')}
    <div class="field-row">${field('due','Due day',kept.due,'type="date"')}${select('priority','Priority',priorities,kept.priority)}</div>
    ${field('assignee','Owner',kept.assignee,'placeholder="Yourself"')}
    <small>A change is saved when you leave its field or press Enter.</small>
    <footer class="form-end"><button class="primary" type="submit">Done</button></footer>`,
    {submit:async()=>{
      saveAll()
      await queue
      // A refused save keeps the window open, so that what was typed is not lost.
      return names.every(name=>form.elements[name].value.trim()===kept[name])?undefined:false
    }})
  form.addEventListener('focusout',event=>{if(names.includes(event.target.name))save(event.target.name)})
  form.addEventListener('keydown',event=>{
    if(event.key!=='Enter'||event.isComposing||!names.includes(event.target.name))return
    event.preventDefault()
    save(event.target.name)
  })
  // Escape leaves the field too.
  $('#dialog').oncancel=event=>{event.preventDefault();saveAll();dismiss()}
}
