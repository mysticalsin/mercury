// What is new, how to use Mercury and what a server is for, all shipped inside the app.
import guide from '../../../../docs/user.md?raw'
import news from '../../../../docs/whats-new.md?raw'
import hosting from '../../../../docs/hosting/README.md?raw'
import trouble from '../../../../docs/hosting/what-to-do.md?raw'
import questions from '../../../../docs/hosting/questions.md?raw'
import {prose} from './conversation.js'
import {on,dialog,button} from './ui.js'

const show=(title,text,more='')=>dialog(title,`<div class="help-text" data-scroll="help" tabindex="0">${prose(text)}</div>
  <footer class="form-end">${more}${button('Close','dismiss','','quiet')}</footer>`,{form:false,width:620})
on('whats-new',()=>show('What’s new',news))
on('guide',()=>show('Using Mercury',guide))
on('hosting',()=>show('Mercury on a server',hosting,button('When something is wrong','hosting-trouble','','btn')))
on('hosting-trouble',()=>show('When something is wrong',trouble,button('Questions to ask first','hosting-questions','','btn')+button('Mercury on a server','hosting','','btn')))
on('hosting-questions',()=>show('Questions to ask first',questions,button('When something is wrong','hosting-trouble','','btn')))
