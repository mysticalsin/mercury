// A screen an agent made on request: data in Mercury's own blocks, checked by the server before it
// was kept. Everything in it is written as text nodes, so nothing a model wrote can become markup.
// A screen only shows. A changed slider or choice is asked about again when the person presses.
import {s,action,get,all,mine} from './state.js'
import {on,rev,toast} from './ui.js'

/** What the person moved and picked, kept across redraws. */
const held=new Map()
const picked=id=>held.get(id)||{}
const written=new Intl.NumberFormat(undefined,{maximumFractionDigits:6})
const figure=(value,unit)=>written.format(value)+(unit?unit==='%'?'%':' '+unit:'')

function el(tag,attrs={},...children){
  const node=document.createElement(tag)
  for(const [name,value] of Object.entries(attrs))if(value!==false&&value!=null)node.setAttribute(name,value===true?'':value)
  for(const child of children)if(child!=null&&child!=='')node.append(child)
  return node
}
const svg=(tag,attrs)=>{
  const node=document.createElementNS('http://www.w3.org/2000/svg',tag)
  for(const [name,value] of Object.entries(attrs))node.setAttribute(name,value)
  return node
}

/** The link from a figure to what it was read in, or the words that there is none. */
function source(j,entry){
  if(entry.bare)return el('small',{class:'screen-bare'},'no source')
  if(!entry.source)return null
  const cited=j.citations[entry.source-1]
  if(!cited||!get(cited.id))return el('small',{},`[${entry.source}] source unavailable`)
  return el('button',{type:'button',class:'link source-link','data-cmd':'knowledge','data-key':cited.id,
    'aria-label':`Source ${entry.source}: ${cited.title}`},`[${entry.source}]`)
}
const entry=(j,item)=>el('li',{},item.time?el('small',{},item.time+' '):null,el('span',{},item.text),
  item.detail?el('small',{},' '+item.detail):null,' ',source(j,item))
const list=(j,items)=>el('ul',{},...items.map(item=>entry(j,item)))

function table(caption,columns,rows){
  return el('div',{class:'table-scroll',role:'region','aria-label':caption||'Table',tabindex:'0'},el('table',{},
    caption?el('caption',{class:'sr'},caption):null,
    el('thead',{},el('tr',{},...columns.map(name=>el('th',{scope:'col'},name)))),
    el('tbody',{},...rows.map(cells=>el('tr',{},...cells.map(cell=>el('td',{},...[cell].flat())))))))
}
/** A drawing for the eye. The table under it says the same to everybody, with the sources. */
function chart(j,block){
  const width=320,height=120,values=block.points.map(p=>p.value)
  const low=Math.min(0,...values),high=Math.max(0,...values),span=high-low||1
  const step=width/values.length,x=i=>step*i+step/2,y=value=>4+(height-8)*(high-value)/span
  const box=svg('svg',{viewBox:`0 0 ${width} ${height}`,class:'screen-chart','aria-hidden':'true',focusable:'false'})
  box.append(svg('line',{x1:0,x2:width,y1:y(0),y2:y(0),class:'screen-axis'}))
  if(block.kind==='bar')values.forEach((value,i)=>box.append(svg('rect',{x:x(i)-step*.35,width:step*.7,
    y:Math.min(y(value),y(0)),height:Math.abs(y(value)-y(0)),class:'screen-bar'})))
  else {
    box.append(svg('polyline',{points:values.map((value,i)=>x(i)+','+y(value)).join(' '),class:'screen-line'}))
    values.forEach((value,i)=>box.append(svg('circle',{cx:x(i),cy:y(value),r:3,class:'screen-bar'})))
  }
  return [el('h4',{},block.title),box,table(block.title,['What',block.unit||'Value','Source'],
    block.points.map(p=>[p.label,figure(p.value),source(j,p)]))]
}
function slider(j,block,n){
  const value=picked(j.id)[n]??block.value
  return [el('label',{class:'field'},block.label,el('input',{type:'range',min:block.min,max:block.max,step:block.step,
    value,'data-screen-slider':j.id,'data-n':n,'data-unit':block.unit,'data-focus':`screen-${j.id}-${n}`,
    'aria-valuetext':figure(value,block.unit)})),
    el('p',{},el('output',{},figure(value,block.unit)),' ',value===block.value?source(j,block):null)]
}
function choice(j,block,n,where){
  const chosen=picked(j.id)[n]
  return [el('fieldset',{},el('legend',{},block.label),...block.options.map((option,i)=>
    el('label',{class:'check'},el('input',{type:'radio',name:`screen-${where}-${j.id}-${n}`,value:option,
      checked:chosen===option,'data-screen-choice':j.id,'data-n':n,'data-focus':`screen-${j.id}-${n}-${i}`}),option)))]
}
function mail(block){
  return [el('h4',{},'Mail draft'),el('p',{},`To ${block.to.join(', ')} · ${block.subject}`),
    el('p',{class:'prewrap'},block.text),
    get(block.card)?el('button',{type:'button',class:'btn','data-cmd':'job','data-key':block.card},'Open the mail card'):
      el('small',{},'The mail card is gone.'),
    el('small',{},'Nothing is sent from here.')]
}
function body(j,block,n,where){
  const title=block.title?el('h4',{},block.title):null
  switch(block.type){
    case 'list':return [title,list(j,block.items)]
    case 'card':return [title,list(j,block.lines)]
    case 'week':return [title,el('div',{class:'screen-week'},...block.days.map(day=>el('section',{'aria-label':day.day},
      el('h5',{},day.day),day.entries.length?list(j,day.entries):el('small',{},'Nothing.'))))]
    case 'table':return [title,table(block.title,[...block.columns,'Source'],block.rows.map(row=>
      [...row.cells.map(cell=>typeof cell==='number'?figure(cell):cell),source(j,row)]))]
    case 'number':return [el('p',{class:'screen-number'},el('strong',{},figure(block.value,block.unit)),' ',
      el('span',{},block.label),' ',source(j,block))]
    case 'chart':return chart(j,block)
    case 'slider':return slider(j,block,n)
    case 'choice':return choice(j,block,n,where)
    case 'mail':return mail(block)
    case 'sources':return [el('h4',{},block.title||'Sources'),el('ol',{},...j.citations.map((cited,i)=>
      el('li',{},get(cited.id)?el('button',{type:'button',class:'link source-link','data-cmd':'knowledge',
        'data-key':cited.id},cited.title):el('small',{},`Source ${i+1} unavailable`))))]
    default:return []
  }
}
const asks=block=>block.type==='slider'||block.type==='choice'
/** The values that differ from what the screen came with. */
function changed(j){
  const now=picked(j.id)
  return j.screen.blocks.flatMap((block,n)=>asks(block)&&now[n]!=null&&now[n]!==block.value?
    [`${block.label} = ${block.type==='slider'?figure(now[n],block.unit):now[n]}`]:[])
}

export function screenCard(j,where='chat'){
  const screen=j.screen
  if(!screen)return ''
  const actions=el('div',{class:'flex wrap'})
  if(screen.blocks.some(asks))actions.append(el('button',{type:'button',class:'primary','data-cmd':'screen-again',
    'data-key':j.id,'data-focus':`screen-${where}-${j.id}-again`,disabled:!changed(j).length},'Ask again'))
  if(mine(j))actions.append(el('button',{type:'button',class:'quiet','data-cmd':'screen-keep','data-key':j.id},
    j.screenKept?'Take off the Canvas':'Keep on the Canvas'))
  if(where==='canvas')actions.append(el('button',{type:'button',class:'link','data-cmd':'job','data-key':j.id},'Open chat'))
  return el('section',{class:'screen-card','aria-label':'Screen: '+screen.title,'data-screen':j.id},
    el('h3',{},screen.title),
    ...screen.blocks.map((block,n)=>el('div',{class:'screen-block'},...body(j,block,n,where))),
    actions).outerHTML
}
/** The screens the person kept, newest first. */
export function keptScreens(){
  const kept=all('job').filter(j=>mine(j)&&j.screenKept&&j.screen).reverse()
  if(!kept.length)return ''
  return `<section class="kept-screens" aria-label="Kept screens">${kept.map(j=>screenCard(j,'canvas')).join('')}</section>`
}

function moved(target,id,value){
  held.set(id,{...picked(id),[target.dataset.n]:value})
  const j=get(id),again=target.closest('.screen-card')?.querySelector('[data-cmd="screen-again"]')
  if(j?.screen&&again)again.disabled=!changed(j).length
}
document.addEventListener('input',event=>{
  const target=event.target,id=target.dataset?.screenSlider
  if(!id)return
  const value=Number(target.value),text=figure(value,target.dataset.unit)
  target.setAttribute('aria-valuetext',text)
  target.closest('.screen-block').querySelector('output').textContent=text
  moved(target,id,value)
})
document.addEventListener('change',event=>{
  const id=event.target.dataset?.screenChoice
  if(id)moved(event.target,id,event.target.value)
})
on('screen-again',async(id,button)=>{
  const j=get(id),values=j?.screen?changed(j):[]
  if(!values.length||button.disabled||!s.ws)return
  button.disabled=true
  try{
    await action('job.send',{thread:j.thread,prompt:`Show “${j.screen.title}” again with ${values.join(', ')}.`},
      {nonce:crypto.randomUUID()})
    held.delete(id)
    toast('Asked again in the chat')
  }finally{button.disabled=false}
})
on('screen-keep',async id=>{
  const j=get(id)
  if(j)await action('screen.keep',{...rev(j),keep:!j.screenKept})
})
