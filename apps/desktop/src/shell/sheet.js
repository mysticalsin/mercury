// A table page: cells kept as CSV, with formulas worked out by a small parser of our own.
// Nothing here is ever run as code.
import {icon} from './icons.js'
import {$,h,on,menu,row,button,toast} from './ui.js'

export const MOST=20000
const WIDTH=130

export function parseCsv(text,separator=',') {
  const rows=[]
  let cells=[],cell='',quoted=false
  const source=String(text).replace(/^\uFEFF/,'')
  for(let i=0;i<source.length;i++){
    const c=source[i]
    if(quoted){
      if(c!=='"')cell+=c
      else if(source[i+1]==='"')cell+=source[++i]
      else quoted=false
    }else if(c==='"'&&!cell)quoted=true
    else if(c===separator){cells.push(cell);cell=''}
    else if(c==='\n'||(c==='\r'&&source[i+1]!=='\n')){cells.push(cell);rows.push(cells);cells=[];cell=''}
    else if(c!=='\r')cell+=c
  }
  if(cell||cells.length){cells.push(cell);rows.push(cells)}
  return rows
}
/** Without the empty rows and columns at the end. */
export function writeCsv(rows,separator=',') {
  const used=rows.map(cells=>cells.findLastIndex(cell=>cell!=='')+1)
  const height=used.findLastIndex(n=>n>0)+1,width=Math.max(0,...used)
  const quote=cell=>cell.includes(separator)||/["\n\r]/.test(cell)?'"'+cell.replaceAll('"','""')+'"':cell
  return rows.slice(0,height).map(cells=>Array.from({length:width},(_,i)=>quote(cells[i]??'')).join(separator)+'\n').join('')
}

export const column=i=>(i>=26?column(Math.floor(i/26)-1):'')+String.fromCharCode(65+i%26)
const columnIndex=letters=>[...letters.toUpperCase()].reduce((n,c)=>n*26+c.charCodeAt(0)-64,0)-1
const NUMBER=/^\s*-?(\d+(\.\d+)?|\.\d+)([eE][+-]?\d+)?\s*$/
// Money, percent and groups of three, as a bank or a spreadsheet writes them. 1200,50 stays text.
const WRITTEN=/^\s*(-?)[$€£]?([1-9]\d{0,2}(?:,\d{3})+(?:\.\d+)?|\d+(?:\.\d+)?|\.\d+)(%?)\s*$/
function read(text) {
  if(NUMBER.test(text))return Number(text)
  const [,minus,digits,percent]=WRITTEN.exec(text)||[]
  if(!digits)return null
  return Number(minus+digits.replaceAll(',',''))/(percent?100:1)
}
const TOKEN=/(\s+)|"((?:[^"]|"")*)"|(#REF!)|(\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|\.\d+)|(\$?[A-Za-z]{1,3}\$?\d+)(?![A-Za-z\d_])|([A-Za-z_][A-Za-z\d_]*)|(<>|<=|>=|[-+*/()=<>,;:])|([\s\S])/g

class Problem {
  constructor(message){this.message=message}
}
const REF='Wrong reference',CHECK='Check the formula',NOT_NUMBER='Not a number'
const fail=message=>{throw new Problem(message)}

function tokens(source) {
  const out=[]
  for(const m of source.matchAll(TOKEN)){
    const [text,space,string,lost,number,ref,name,sign,other]=m
    if(space)continue
    if(string!==undefined)out.push({type:'string',value:string.replaceAll('""','"'),m})
    else if(lost)out.push({type:'lost',m})
    else if(number)out.push({type:'number',value:Number(number),m})
    else if(ref){
      const [,letters,digits]=ref.match(/^\$?([A-Za-z]+)\$?(\d+)$/)
      out.push({type:'ref',row:Number(digits)-1,col:columnIndex(letters),m})
    }else if(name)out.push({type:'name',value:name.toUpperCase(),m})
    else if(sign)out.push({type:sign,m})
    else if(other)out.push({type:'bad',value:text,m})
  }
  return out
}
const FUNCTIONS=new Set(['SUM','AVERAGE','MIN','MAX','COUNT','ROUND','IF'])
function parse(source) {
  if(source.length>2000)fail('This formula is too long')
  const list=tokens(source),refs=[]
  let at=0,depth=0
  const peek=()=>list[at]?.type
  const take=type=>peek()===type&&list[at++]
  const need=type=>take(type)||fail(CHECK)
  const inSheet=t=>t.row>=0&&t.row<MOST&&t.col<702
  function primary() {
    if(++depth>60)fail('This formula is nested too deeply')
    let node
    const token=list[at++]
    if(!token)fail(CHECK)
    if(token.type==='number'||token.type==='string')node={op:'value',value:token.value}
    else if(token.type==='lost')node={op:'lost'}
    else if(token.type==='-')node={op:'neg',a:primary()}
    else if(token.type==='+')node=primary()
    else if(token.type==='('){
      node=compare()
      need(')')
    }else if(token.type==='ref'){
      if(take(':')){
        const end=need('ref')
        if(!inSheet(token)||!inSheet(end))node={op:'lost'}
        else{
          node={op:'range',top:Math.min(token.row,end.row),bottom:Math.max(token.row,end.row),
            left:Math.min(token.col,end.col),right:Math.max(token.col,end.col)}
          refs.push(node)
        }
      }else if(!inSheet(token))node={op:'lost'}
      else{
        node={op:'ref',row:token.row,col:token.col}
        refs.push({top:token.row,bottom:token.row,left:token.col,right:token.col})
      }
    }else if(token.type==='name'){
      if(token.value==='TRUE'||token.value==='FALSE')node={op:'value',value:token.value==='TRUE'}
      else{
        if(!FUNCTIONS.has(token.value))fail('Unknown name '+token.value)
        need('(')
        const args=[]
        if(!take(')')){
          do args.push(compare())
          while(take(',')||take(';'))
          need(')')
        }
        node={op:'call',name:token.value,args}
      }
    }else fail(CHECK)
    depth--
    return node
  }
  const binary=(next,signs)=>()=>{
    let node=next()
    while(signs.includes(peek())){
      const sign=list[at++].type
      node={op:sign,a:node,b:next()}
    }
    return node
  }
  const product=binary(primary,['*','/'])
  const sum=binary(product,['+','-'])
  const compare=binary(sum,['=','<>','<','>','<=','>='])
  const tree=compare()
  if(at<list.length)fail(CHECK)
  return {tree,refs}
}

const literal=source=>source===''?null:source.startsWith("'")?source.slice(1):read(source)??source
const numeric=value=>{
  if(value instanceof Problem)throw value
  if(value===null)return 0
  if(typeof value==='boolean')return Number(value)
  if(typeof value==='number')return value
  return read(value)??fail(NOT_NUMBER)
}
function run(node,get,known) {
  const one=child=>run(child,get,known)
  const scalar=child=>{
    const value=one(child)
    if(value instanceof Problem)throw value
    return value
  }
  switch(node.op){
    case 'value':return node.value
    case 'lost':return fail(REF)
    case 'ref':return get(node.row,node.col)
    case 'range':return fail('Use a range inside SUM, AVERAGE, MIN, MAX or COUNT')
    case 'neg':return -numeric(one(node.a))
    case 'call':break
    default:{
      if('+-*/'.includes(node.op)){
        const a=numeric(one(node.a)),b=numeric(one(node.b))
        if(node.op==='/'&&!b)fail('Division by zero')
        const result=node.op==='+'?a+b:node.op==='-'?a-b:node.op==='*'?a*b:a/b
        return Number.isFinite(result)?result:fail('The number is too large')
      }
      let a=scalar(node.a)??0,b=scalar(node.b)??0
      if(typeof a!==typeof b){
        if(typeof a==='string'||typeof b==='string'){a=String(a);b=String(b)}
        else{a=Number(a);b=Number(b)}
      }
      if(typeof a==='string'){a=a.toLowerCase();b=b.toLowerCase()}
      return {'=':a===b,'<>':a!==b,'<':a<b,'>':a>b,'<=':a<=b,'>=':a>=b}[node.op]
    }
  }
  const {name,args}=node
  if(name==='IF'){
    if(args.length<2||args.length>3)fail('IF takes a test, a value and another value')
    const test=scalar(args[0])
    if(typeof test==='string')fail(NOT_NUMBER)
    return test?scalar(args[1]):args[2]?scalar(args[2]):false
  }
  if(name==='ROUND'){
    if(!args.length||args.length>2)fail('ROUND takes a number and how many places')
    const places=args[1]?Math.trunc(numeric(one(args[1]))):0
    const value=numeric(one(args[0])),scale=10**Math.max(-12,Math.min(places,12))
    return Math.sign(value)*Math.round(Math.abs(value)*scale*(1+Number.EPSILON))/scale
  }
  let total=0,count=0,low=Infinity,high=-Infinity
  // Text with digits in it may have been meant as a number, so the person is told it did not count.
  const skip=(value,r,c)=>{
    if(name!=='COUNT'&&typeof value==='string'&&/\d/.test(value))known.left.add(r+':'+c)
  }
  const add=n=>{
    total+=n
    count++
    if(n<low)low=n
    if(n>high)high=n
  }
  // A formula that is one range carries on from a shorter one that starts at the same place, so a
  // running total does not add the whole column up again on every row.
  const spot=args.length===1&&args[0].op==='range'?(name==='COUNT'?'#':'')+args[0].top+':'+args[0].left+':'+args[0].right:''
  let first=args[0]?.top
  const before=known.totals.get(spot)
  if(before&&before.bottom<=args[0].bottom){
    ({total,count,low,high}=before)
    first=before.bottom+1
  }
  for(const arg of args){
    if(arg.op==='range'){
      if(!spot)first=arg.top
      const last=Math.min(arg.bottom,known.height-1)
      for(let r=first;r<=last;r++)for(let c=arg.left;c<=arg.right;c++){
        const value=get(r,c)
        if(value instanceof Problem)throw value
        if(typeof value==='number')add(value)
        else skip(value,r,c)
      }
      if(spot)known.totals.set(spot,{bottom:last,total,count,low,high})
    }else if(arg.op==='ref'){
      const value=scalar(arg)
      if(typeof value==='number')add(value)
      else skip(value,arg.row,arg.col)
    }else add(numeric(one(arg)))
  }
  if(name==='SUM')return total
  if(name==='COUNT')return count
  if(name==='AVERAGE')return count?total/count:fail('Division by zero')
  return count?(name==='MIN'?low:high):0
}

/**
 * Every formula worked out: a map from `row:col` to its value or its Problem. Its `left` holds the
 * cells that a total passed over.
 */
export function compute(rows) {
  const done=new Map(),parsed=new Map(),busy=new Set(),formulas=[]
  const height=rows.length,width=Math.max(0,...rows.map(cells=>cells.length))
  // Per column, the rows with a formula and how many of those, from the top, are worked out.
  const lines=Array.from({length:width},()=>[]),ready=Array(width).fill(0)
  const known={height,totals:new Map(),left:new Set()}
  done.left=known.left
  rows.forEach((cells,r)=>cells.forEach((source,c)=>{
    if(source.startsWith('=')){
      formulas.push([r,c])
      lines[c].push(r)
    }
  }))
  // The first place in a sorted list that is not below `line`.
  const from=(list,line)=>{
    let low=0,high=list.length
    while(low<high){
      const middle=(low+high)>>1
      if(list[middle]<line)low=middle+1
      else high=middle
    }
    return low
  }
  const get=(r,c)=>{
    const source=rows[r]?.[c]??''
    if(!source.startsWith('='))return literal(source)
    const key=r+':'+c
    return done.has(key)?done.get(key):new Problem('Circle: this formula depends on itself')
  }
  // Worked from a list, not by calling itself, so that a long chain of cells cannot overflow.
  for(const start of formulas){
    const stack=[start]
    while(stack.length){
      const [r,c]=stack.at(-1),key=r+':'+c
      if(done.has(key)){stack.pop();continue}
      let formula=parsed.get(key)
      if(formula===undefined){
        try{formula=parse(rows[r][c].slice(1))}
        catch(problem){
          if(!(problem instanceof Problem))throw problem
          done.set(key,problem)
          continue
        }
        parsed.set(key,formula)
      }
      if(!busy.has(key)){
        busy.add(key)
        const before=stack.length
        for(const ref of formula.refs)for(let col=ref.left;col<=Math.min(ref.right,width-1);col++){
          const list=lines[col]
          while(ready[col]<list.length&&done.has(list[ready[col]]+':'+col))ready[col]++
          for(let i=Math.max(ready[col],from(list,ref.top));i<list.length&&list[i]<=ref.bottom;i++){
            const next=list[i]+':'+col
            if(!done.has(next)&&!busy.has(next))stack.push([list[i],col])
          }
        }
        if(stack.length>before)continue
      }
      try{done.set(key,run(formula.tree,get,known))}
      catch(problem){
        if(!(problem instanceof Problem))throw problem
        done.set(key,problem)
      }
      busy.delete(key)
      stack.pop()
    }
  }
  return done
}
const show=value=>value instanceof Problem?value.message:typeof value==='number'?String(Number(value.toPrecision(12))):
  typeof value==='boolean'?String(value).toUpperCase():value??''
/** The quiet line under a table, or nothing. */
function leftOut({left}) {
  if(!left.size)return ''
  const places=[...left].map(key=>key.split(':').map(Number)).sort(([a,b],[c,d])=>a-c||b-d)
  const names=places.slice(0,5).map(([r,c])=>column(c)+(r+1)).join(', ')+(left.size>5?' and '+(left.size-5)+' more':'')
  return (left.size===1?'1 cell was left out: ':left.size+' cells were left out: ')+names
}
/** What each cell shows: a formula's result, anything else as it was typed. */
export function shown(rows,results=compute(rows)) {
  return rows.map((cells,r)=>cells.map((source,c)=>source.startsWith('=')?show(results.get(r+':'+c)):
    source.startsWith("'")?source.slice(1):source))
}
// Text that starts like a formula is marked as text, so a spreadsheet does not run it. In French or
// German settings a spreadsheet begins a new cell at each semicolon, so every part is looked at.
const guarded=value=>value.split(/(?<=[;\t\n\r])/).map((part,n)=>
  (n?/^[=+\-@]/:/^[=+\-@\t\r]/).test(part)&&read(part.replace(/[;\t\n\r]$/,''))===null?"'"+part:part).join('')
/** The values, for another program. No formula leaves. */
export const exportRows=rows=>shown(rows).map(cells=>cells.map(guarded))
/** A cell from a file or another program is words, never a formula. */
export const fromOutside=rows=>rows.map(cells=>cells.map(cell=>cell.startsWith('=')?"'"+cell:cell))

/** Rewrites the references of a formula after rows or columns moved. `map(row,col,end)` gives the new place or null. */
function moveRefs(source,map) {
  if(!source.startsWith('='))return source
  const body=source.slice(1),list=tokens(body)
  let out='',from=0
  const name=place=>column(place.col)+(place.row+1)
  for(let i=0;i<list.length;i++){
    const token=list[i]
    if(token.type!=='ref')continue
    const end=list[i+1]?.type===':'&&list[i+2]?.type==='ref'?list[i+2]:null
    let text
    if(end){
      const a=map(token.row,token.col,'first'),b=map(end.row,end.col,'last')
      text=a&&b&&a.row<=b.row&&a.col<=b.col?name(a)+':'+name(b):'#REF!'
      i+=2
    }else{
      const place=map(token.row,token.col)
      text=place?name(place):'#REF!'
    }
    out+=body.slice(from,token.m.index)+text
    const last=end||token
    from=last.m.index+last.m[0].length
  }
  return '='+out+body.slice(from)
}
/**
 * `change` is `{add|remove|swap, at, axis:'row'|'col'}`. Every formula follows the cells it names.
 */
export function reshape(rows,{type,axis,at}) {
  const width=Math.max(1,...rows.map(cells=>cells.length))
  let next=rows.map(cells=>Array.from({length:width},(_,i)=>cells[i]??''))
  const places=(list,empty)=>{
    if(type==='add')list.splice(at,0,empty())
    else if(type==='remove')list.splice(at,1)
    else [list[at],list[at+1]]=[list[at+1],list[at]]
  }
  if(axis==='row')places(next,()=>Array(width).fill(''))
  else next.forEach(cells=>places(cells,()=>''))
  const map=(r,c,end)=>{
    let n=axis==='row'?r:c
    if(type==='add'){if(n>=at)n++}
    else if(type==='remove'){
      if(n>at)n--
      else if(n===at){
        if(!end)return null
        if(end==='last')n--
      }
    }else if(!end){
      if(n===at)n++
      else if(n===at+1)n--
    }
    return n<0?null:axis==='row'?{row:n,col:c}:{row:r,col:n}
  }
  return next.map(cells=>cells.map(cell=>moveRefs(cell,map)))
}

function padded(rows,height,width) {
  const wide=Math.max(width,...rows.map(cells=>cells.length))
  return Array.from({length:Math.max(height,rows.length)},(_,r)=>Array.from({length:wide},(_,c)=>rows[r]?.[c]??''))
}
/** A new table has room to type in, but never more cells than a table holds. */
function opened(rows) {
  const width=Math.max(Math.min(6,Math.floor(MOST/Math.max(1,rows.length))),1,...rows.map(cells=>cells.length))
  return padded(rows,Math.min(20,Math.floor(MOST/width)),width)
}
const headings=(width,widths)=>'<colgroup><col class="sheet-number">'+
  Array.from({length:width},(_,i)=>`<col style="width:${widths[i]||WIDTH}px">`).join('')+'</colgroup>'
function tableHtml(rows,values,look,editing) {
  const width=rows[0]?.length||0
  return `<table class="sheet-cells${look.heading?' with-heading':''}" style="width:${48+Array.from({length:width},(_,i)=>look.widths[i]||WIDTH).reduce((a,b)=>a+b,0)}px">
    ${headings(width,look.widths)}<thead><tr><th aria-label="Row"></th>${Array.from({length:width},(_,c)=>`<th scope="col" data-col="${c}">${column(c)}${editing?'<i class="sheet-grip" aria-hidden="true"></i>':''}</th>`).join('')}</tr></thead>
    <tbody>${rows.map((cells,r)=>`<tr><th scope="row">${r+1}</th>${cells.map((_,c)=>`<td data-r="${r}" data-c="${c}">${h(values[r][c])}</td>`).join('')}</tr>`).join('')}</tbody></table>`
}
/** A table that is only read. */
export function readTable(text,look) {
  const rows=padded(parseCsv(text),1,1),results=compute(rows)
  return `<div class="sheet-view">${tableHtml(rows,shown(rows,results),{widths:look?.widths||[],heading:!!look?.heading},false)}</div><small class="sheet-left">${h(leftOut(results))}</small>`
}

let current=null
const sheets=new WeakMap()
/** `options.change(text,look)` hears every edit, `options.save()` answers ⌘S. */
export function createSheet(text,look,options={}) {
  const root=document.createElement('div')
  root.className='sheet'
  let rows=opened(parseCsv(text))
  let widths=[...(look?.widths||[])],heading=!!look?.heading
  let at={r:0,c:0},anchor={r:0,c:0},values=[],results=new Map(),past=[],future=[]
  const state=()=>({rows:rows.map(cells=>[...cells]),widths:[...widths],heading})
  const value=()=>writeCsv(rows)
  const style=()=>({widths:Array.from({length:widths.length},(_,i)=>widths[i]||WIDTH),heading})
  const changed=()=>options.change?.(value(),style())
  const cell=(r,c)=>$('tbody',root)?.rows[r]?.cells[c+1]
  const field=()=>$('.sheet-input',root)
  const remember=()=>{
    past.push(state())
    if(past.length>50)past.shift()
    future=[]
  }
  function calculate() {
    results=compute(rows)
    return shown(rows,results)
  }
  function draw() {
    values=calculate()
    root.innerHTML=`<div class="sheet-tools flex wrap">
      ${button('Rows'+icon('ChevronDown',13),'sheet-menu','row','btn','aria-haspopup="menu"')}
      ${button('Columns'+icon('ChevronDown',13),'sheet-menu','col','btn','aria-haspopup="menu"')}
      <label class="check"><input type="checkbox" class="sheet-heading" ${heading?'checked':''}>Heading row</label>
      <div class="fill"></div><small>Start a cell with = to calculate: SUM, AVERAGE, MIN, MAX, COUNT, ROUND, IF.</small></div>
      <div class="sheet-bar flex"><b class="sheet-name"></b><span class="sheet-source clip"></span><span class="sheet-problem" role="status"></span></div>
      <div class="sheet-view" tabindex="0" role="grid" aria-label="Table">${tableHtml(rows,values,{widths,heading},true)}</div>
      <small class="sheet-left" role="status">${h(leftOut(results))}</small>`
    mark()
  }
  function refresh() {
    const next=calculate()
    next.forEach((cells,r)=>cells.forEach((text,c)=>{
      if(values[r]?.[c]!==text){
        const td=cell(r,c)
        if(td)td.textContent=text
      }
    }))
    values=next
    $('.sheet-left',root).textContent=leftOut(results)
    mark()
  }
  const block=()=>({top:Math.min(at.r,anchor.r),bottom:Math.max(at.r,anchor.r),left:Math.min(at.c,anchor.c),right:Math.max(at.c,anchor.c)})
  function mark() {
    for(const td of root.querySelectorAll('td.chosen,td.here'))td.classList.remove('chosen','here')
    const {top,bottom,left,right}=block()
    if(top!==bottom||left!==right)for(let r=top;r<=bottom;r++)for(let c=left;c<=right;c++)cell(r,c)?.classList.add('chosen')
    const td=cell(at.r,at.c)
    td?.classList.add('here')
    td?.scrollIntoView?.({block:'nearest',inline:'nearest'})
    const source=rows[at.r][at.c]
    $('.sheet-name',root).textContent=column(at.c)+(at.r+1)
    $('.sheet-source',root).textContent=source
    const value=results.get(at.r+':'+at.c)
    $('.sheet-problem',root).textContent=value instanceof Problem?value.message:''
  }
  function select(r,c,keep=false) {
    at={r:Math.max(0,Math.min(r,rows.length-1)),c:Math.max(0,Math.min(c,rows[0].length-1))}
    if(!keep)anchor={...at}
    mark()
  }
  const focus=()=>$('.sheet-view',root).focus({preventScroll:true})
  function grow(height,width) {
    if(height*width>MOST&&(height>rows.length||width>rows[0].length)){
      toast('A table holds up to 20,000 cells.',true)
      return false
    }
    rows=padded(rows,height,width)
    return true
  }
  function write(r,c,text) {
    if(rows[r][c]===text)return
    remember()
    rows[r][c]=text
    refresh()
    changed()
  }
  function type(start) {
    const td=cell(at.r,at.c)
    if(!td||field())return
    const input=document.createElement('input')
    input.className='sheet-input'
    input.setAttribute('aria-label','Cell '+column(at.c)+(at.r+1))
    input.value=start??rows[at.r][at.c]
    const {r,c}=at
    let done=false
    input.finish=keep=>{
      if(done)return
      done=true
      const text=input.value
      input.remove()
      td.textContent=values[r][c]
      if(keep)write(r,c,text)
    }
    input.onblur=()=>input.finish(true)
    td.textContent=''
    td.append(input)
    input.focus()
  }
  function reshapeAt(type,axis) {
    const index=axis==='row'?at.r:at.c,size=axis==='row'?rows.length:rows[0].length
    let change={type,axis,at:index}
    if(type==='after')change={type:'add',axis,at:index+1}
    if(type==='back')change={type:'swap',axis,at:index-1}
    if(type==='forward')change={type:'swap',axis,at:index}
    if(change.type==='swap'&&(change.at<0||change.at+1>=size))return
    if(change.type==='remove'&&size<2)return
    if(change.type==='add'&&(size+1)*(axis==='row'?rows[0].length:rows.length)>MOST)return toast('A table holds up to 20,000 cells.',true)
    remember()
    rows=reshape(rows,change)
    if(axis==='col'){
      const list=Array.from({length:size},(_,i)=>widths[i]||0)
      if(change.type==='add')list.splice(change.at,0,0)
      else if(change.type==='remove')list.splice(change.at,1)
      else [list[change.at],list[change.at+1]]=[list[change.at+1],list[change.at]]
      widths=list.map(n=>n||WIDTH)
    }
    const step=type==='back'?-1:type==='forward'||type==='after'?1:0
    if(axis==='row')at.r=Math.max(0,Math.min(at.r+step,rows.length-1))
    else at.c=Math.max(0,Math.min(at.c+step,rows[0].length-1))
    anchor={...at}
    draw()
    changed()
    focus()
  }
  function widen(c,by) {
    widths=Array.from({length:rows[0].length},(_,i)=>widths[i]||WIDTH)
    widths[c]=Math.max(40,Math.min(800,Math.round(widths[c]+by)))
    $(`colgroup col:nth-child(${c+2})`,root).style.width=widths[c]+'px'
    $('table',root).style.width=48+widths.reduce((a,b)=>a+b,0)+'px'
  }
  function restore(from,to) {
    if(!from.length)return
    to.push(state())
    ;({rows,widths,heading}=from.pop())
    select(at.r,at.c)
    draw()
    changed()
    focus()
  }
  function paste(text) {
    const pasted=fromOutside(parseCsv(text,'\t'))
    if(!pasted.length)return
    const {top,left}=block()
    const height=Math.max(rows.length,top+pasted.length),width=Math.max(rows[0].length,left+Math.max(...pasted.map(cells=>cells.length)))
    const before=state()
    if(!grow(height,width))return
    past.push(before)
    future=[]
    pasted.forEach((cells,r)=>cells.forEach((text,c)=>rows[top+r][left+c]=text))
    at={r:top+pasted.length-1,c:left+pasted.at(-1).length-1}
    anchor={r:top,c:left}
    draw()
    changed()
    focus()
  }
  const copied=()=>{
    const {top,bottom,left,right}=block()
    const all=exportRows(rows)
    // Tabs and line breaks inside one cell are quoted, as spreadsheets expect.
    return all.slice(top,bottom+1).map(cells=>cells.slice(left,right+1)
      .map(text=>/[\t\n\r"]/.test(text)?'"'+text.replaceAll('"','""')+'"':text).join('\t')).join('\n')
  }
  function keys(event) {
    const command=event.metaKey||event.ctrlKey,key=event.key
    if(command&&['s','z'].includes(key.toLowerCase())&&!event.target.matches('.sheet-tools input'))event.stopPropagation()
    if(command&&key.toLowerCase()==='s'){
      event.preventDefault()
      field()?.finish(true)
      return options.save?.()
    }
    const input=field()
    if(input&&event.target===input){
      if(event.isComposing)return
      if(key==='Escape'){
        event.preventDefault()
        event.stopPropagation()
        input.finish(false)
        focus()
      }else if(key==='Enter'||key==='Tab'){
        event.preventDefault()
        input.finish(true)
        const back=event.shiftKey?-1:1
        if(key==='Enter')select(at.r+back,at.c)
        else select(at.r,at.c+back)
        focus()
      }
      return
    }
    if(!event.target.matches('.sheet-view'))return
    if(command&&key.toLowerCase()==='z'){
      event.preventDefault()
      return event.shiftKey?restore(future,past):restore(past,future)
    }
    const step={ArrowUp:[-1,0],ArrowDown:[1,0],ArrowLeft:[0,-1],ArrowRight:[0,1]}[key]
    if(step){
      event.preventDefault()
      return select(at.r+step[0],at.c+step[1],event.shiftKey)
    }
    if(key==='Tab'){
      const last=event.shiftKey?at.c===0:at.c===rows[0].length-1
      if(last)return
      event.preventDefault()
      return select(at.r,at.c+(event.shiftKey?-1:1))
    }
    if(key==='Enter'||key==='F2'){
      event.preventDefault()
      return type()
    }
    if(key==='Delete'||key==='Backspace'){
      event.preventDefault()
      const {top,bottom,left,right}=block()
      remember()
      for(let r=top;r<=bottom;r++)for(let c=left;c<=right;c++)rows[r][c]=''
      refresh()
      return changed()
    }
    if(key.length===1&&!command&&!event.altKey){
      event.preventDefault()
      type(key)
    }
  }
  let last=null
  root.addEventListener('focusin',event=>last=event.target)
  root.addEventListener('keydown',keys)
  root.addEventListener('copy',event=>{
    if(field())return
    event.preventDefault()
    event.clipboardData.setData('text/plain',copied())
  })
  root.addEventListener('paste',event=>{
    if(field())return
    event.preventDefault()
    paste(event.clipboardData.getData('text/plain'))
  })
  root.addEventListener('click',event=>{
    const td=event.target.closest('td')
    if(!td||event.target.matches('input'))return
    select(+td.dataset.r,+td.dataset.c,event.shiftKey)
    focus()
  })
  root.addEventListener('dblclick',event=>{
    if(event.target.closest('td')&&!event.target.matches('input'))type()
  })
  root.addEventListener('change',event=>{
    if(!event.target.matches('.sheet-heading'))return
    remember()
    heading=event.target.checked
    $('table',root).classList.toggle('with-heading',heading)
    changed()
  })
  root.addEventListener('pointerdown',event=>{
    const grip=event.target.closest('.sheet-grip')
    if(!grip)return
    event.preventDefault()
    remember()
    const c=+grip.parentElement.dataset.col
    let x=event.clientX
    const move=e=>{
      widen(c,e.clientX-x)
      x=e.clientX
    }
    const up=()=>{
      document.removeEventListener('pointermove',move)
      document.removeEventListener('pointerup',up)
      changed()
    }
    document.addEventListener('pointermove',move)
    document.addEventListener('pointerup',up)
  })
  const api={
    element:root,value,look:style,
    menu(axis,anchorElement) {
      current=api
      const rowsMenu=axis==='row'
      const choices=rowsMenu?[['add','Add row above'],['after','Add row below'],['back','Move row up'],['forward','Move row down'],['remove','Delete row']]:
        [['add','Add column left'],['after','Add column right'],['back','Move column left'],['forward','Move column right'],['remove','Delete column'],['wider','Wider'],['narrower','Narrower']]
      menu(anchorElement,choices.map(([name,label])=>row('',label,'sheet-op',name+'|'+axis)).join(''),{width:210,label:rowsMenu?'Rows':'Columns'})
    },
    op(name,axis) {
      if(name==='wider'||name==='narrower'){
        remember()
        widen(at.c,name==='wider'?30:-30)
        changed()
      }else reshapeAt(name,axis)
    },
    undo:()=>restore(past,future),redo:()=>restore(future,past),can:name=>!!(name==='undo'?past:future).length,
    /** The page was drawn around the table again. */
    restore(){
      if(last&&root.contains(last)&&document.activeElement===document.body)last.focus({preventScroll:true})
    },
    destroy(){}
  }
  sheets.set(root,api)
  draw()
  return api
}
on('sheet-menu',(axis,el)=>sheets.get(el.closest('.sheet'))?.menu(axis,el))
on('sheet-op',value=>current?.op(...value.split('|')))
