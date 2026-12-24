// The browser on a phone, upright or lying: what a style alone cannot do. Its looks are in phone.css.
import {s,draw} from './state.js'
import {on,dialog,footer,toast} from './ui.js'
import {keepText,sendFile} from './capture.js'
import {ValidationError} from './validation.js'

/** The same question phone.css asks: a narrow window, or a phone lying on its side. */
export const PHONE='(max-width:760px), (max-height:500px) and (pointer:coarse)'

// The open list lies over the page. A tap on what it leaves free closes it: the shade there belongs to the work area.
document.addEventListener('click',event=>{
  if(!s.narrowList||!event.target.classList?.contains('work-area'))return
  s.narrowList=false
  draw()
})

// The keyboard of an iPhone lies over the page without making it shorter, so the page takes the height still in sight.
const sight=window.visualViewport
function fit() {
  const style=document.documentElement.style
  if(!window.matchMedia?.(PHONE).matches)return style.removeProperty('--visible-height')
  // Enlarged by two fingers, what is in sight says nothing about the keyboard.
  if(sight.scale>1.01)return
  style.setProperty('--visible-height',Math.round(sight.height)+'px')
  window.scrollTo(0,0)
  const field=document.activeElement
  if(field?.matches('textarea,input'))field.scrollIntoView({block:'nearest'})
}
if(sight) {
  sight.addEventListener('resize',fit)
  sight.addEventListener('scroll',fit)
}

// Quick capture, as the small window of the Mac does it, with the camera of the phone. Command N opens it too.
on('phone-capture',()=>dialog('Quick capture',
  `<label class="field">What to keep<textarea name="words" rows="4" placeholder="Write or paste anything"></textarea></label>
  <label class="field">Take a photo<input type="file" name="photo" accept="image/*" capture="environment"></label>
  <label class="field">Or choose files<input type="file" name="files" multiple></label>
  <label class="field">Folder<input name="folder" placeholder="Inbox" autocomplete="off"></label>${footer('Save')}`,{
    submit:async(_,form)=>{
      const words=form.elements.words, text=words.value.trim()
      const files=[...form.elements.photo.files,...form.elements.files.files]
      if(!text&&!files.length)throw new ValidationError('There is nothing to save yet.')
      const messages=[], refused=[]
      let kept=false
      // What is typed while a page is read would be emptied or closed away with the rest.
      words.readOnly=true
      try {
        if(text) {
          messages.push(await keepText(text,form.elements.folder.value.trim()))
          // Kept once. Trying a file again must not keep the words a second time.
          words.value=''
          kept=true
        }
        for(const file of files) {
          const saved=await sendFile(file,form.elements.folder.value.trim())
          if(saved.notes.length||saved.already) {
            messages.push(saved.message)
            kept=true
          } else refused.push(...saved.refused)
        }
      } finally { words.readOnly=false }
      // A photo taken here may be nowhere else, so the dialog keeps it until the person lets it go.
      if(refused.length)throw new ValidationError([...refused,...kept?['The rest was saved.']:[]].join(' '))
      toast([...new Set(messages)].join(' '))
    }
  }))
