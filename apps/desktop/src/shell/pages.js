// Only declarative data blocks are interpreted. Files never provide executable markup.
import {s,get,all,runs,waiting,afterDraw} from './state.js'
import {$,$$,h,button,ib,empty} from './ui.js'
import {icon} from './icons.js'
import {render} from './markdown.js'
import {chatLink} from './reader.js'
import {resource} from './api.js'

const fence='\x60\x60\x60'
const linesOf=text=>text.trim().split(/\r?\n/).map(k=>k.trim()).filter(Boolean)
export function pageHelp(){
  return `<details class="page-help"><summary>Formatting and live pages</summary>
    <p>Use # headings, numbered lists and **bold**. For a presentation, begin with #!slides and put --- on a separate line between slides. Use #!play to play slides automatically.</p>
    <p>Data blocks are local to this reader. The dashboard counts the items each viewer can see.</p>
    <pre>${fence}chart
Orders | 14
Returns | 2
${fence}

${fence}diagram
Proposal -> Review -> Release
${fence}

${fence}dashboard
${fence}</pre></details>`
}
function chart(text) {
  const pairs=linesOf(text).map(line=>line.split('|'))
  if(!pairs.length || pairs.length>200 || pairs.some(([label,n])=>!label.trim() || !n?.trim() || !Number.isFinite(+n))) return '<p class="danger">Enter up to 200 rows of label | number.</p>'
  const max=Math.max(...pairs.map(([,n])=>Math.abs(+n)))||1
  const entries=pairs.map(([label,value])=>`<li><span>${h(label)}</span><i aria-hidden="true" style="width:${Math.abs(+value)/max*100}%;background:var(${+value<0?'--danger':'--accent'})"></i><b>${h(value)}</b></li>`)
  return `<ul class="page-chart" aria-label="Bar chart">${entries.join('')}</ul>`
}
function diagram(text) {
  const entries=linesOf(text)
  if(entries.length>100) return '<p class="danger">Use up to 100 diagram rows.</p>'
  return entries.map(row=>`<ol class="page-diagram">${row.split(/\s*->\s*/).map(label=>`<li>${h(label)}</li>`).join(icon('ArrowRight',18))}</ol>`).join('')
}
function dashboard(){
  const jobs=runs()
  const data=[
    ['Needs you',waiting().length,'canvas'],
    ['Working now',jobs.filter(j=>['queued','running'].includes(j.status)).length,'canvas'],
    ['Completed',jobs.filter(j=>j.status==='completed').length,'canvas'],
    ['Brain',all('knowledge').filter(k=>k.state==='approved').length,'brain']
  ]
  return data.map(([k,n,link])=>button(`<b>${n}</b>${k}`,'go',link)).join('')
}
afterDraw(()=>{ for(const grid of $$('.preview-frame .page-dashboard')) grid.innerHTML=dashboard() })
function fenced(lang,body) {
  if(lang==='notes')return `<details class="deck-notes"><summary>Speaker notes</summary><p class="prewrap">${h(body)}</p></details>`
  if(lang==='chart')return chart(body)
  if(lang==='diagram')return diagram(body)
  if(lang==='dashboard')return `<div class="page-dashboard">${dashboard()}</div>`
  return null
}
/** How a page's links, pictures and data blocks are drawn. A picture from anywhere else is never loaded. */
export const hooks={
  fenced,
  link:(url,label)=>label===undefined?chatLink(url):
    /^https?:\/\//i.test(url)?`<button type="button" class="link chat-link" data-cmd="open-web" data-key="${h(url)}">${h(label)}</button>`:h(label),
  picture:(address,words)=>{
    const id=address.match(/^mercury:file\/([\w-]+)$/)?.[1]
    if(id&&get(id)?.type==='Images')return `<img class="page-picture" src="${resource(s.ws.id,id)}" alt="${h(words)}">`
    return `<span class="muted">Picture not available${words?': '+h(words):''}</span>`
  }
}
const documentBlocks=text=>render(text,hooks)
export function renderPage(text) {
  if(!text.trim()) return empty('FileText','This page is empty','')
  const start=text.match(/^#!(slides|play)\r?\n/)
  if(!start) return `<article class="page-text">${documentBlocks(text)}</article>`
  const slides=text.slice(start[0].length).split(/^---\s*$/m)
  if(slides.length>150) return '<p class="danger">Use up to 150 slides.</p>'
  return `<section class="slides" tabindex="0" aria-label="Presentation" data-auto="${start[1]==='play'}">
    ${slides.map((body,i)=>`<article class="page-text" ${i?'hidden':''}>${documentBlocks(body)}</article>`).join('')}
    <footer>${ib('ChevronLeft','Previous slide','slide-back')}<span aria-live="polite"></span>
      ${ib('ChevronRight','Next slide','slide-forward')}${ib('Play','Play','slide-play')}</footer></section>`
}
export function activatePage(box) {
  const deck=$('.slides',box)
  if(!deck) return
  const allSlides=$$('article',deck)
  let index=0,timer=null
  const controls=$$('button.ib',deck)
  const [back,next,play]=controls
  // These controls own local presentation state and never dispatch workspace actions.
  controls.forEach(b=>b.removeAttribute('data-cmd'))
  function show(i) {
    allSlides[index].hidden=true
    index=Math.min(Math.max(i,0),allSlides.length-1)
    allSlides[index].hidden=false
    back.disabled=!index
    next.disabled=index===allSlides.length-1
    $('footer span',deck).textContent=`${index+1} / ${allSlides.length}`
  }
  function auto(run){
    clearInterval(timer)
    timer=null
    if(run){
      if(index===allSlides.length-1) show(0)
      timer=setInterval(()=>{
        if(!deck.isConnected||index>=allSlides.length-1) auto(false)
        else show(index+1)
      },4500)
    }
    const label=run?'Pause':'Play'
    play.setAttribute('aria-label',label)
    play.dataset.tip=label
    play.innerHTML=icon(label)
  }
  play.onclick=()=>auto(!timer)
  back.onclick=()=>{auto(false);show(index-1)}
  next.onclick=()=>{auto(false);show(index+1)}
  deck.onkeydown=e=>{
    if(e.key==='ArrowRight') next.click()
    else if(e.key==='ArrowLeft') back.click()
    else return
    e.preventDefault()
  }
  show(0)
  if(deck.dataset.auto==='true'&&!matchMedia('(prefers-reduced-motion:reduce)').matches) auto(true)
}
