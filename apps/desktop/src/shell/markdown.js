// Markdown as blocks. Every block keeps its own source text, so a page that is opened and saved
// without a change stays the same byte for byte, and only an edited block is written anew.
// Text from files and models is untrusted: everything shown goes through h().
import {h} from './ui.js'

const FENCE=/^ {0,3}(\x60{3,}|~{3,})/
const HEADING=/^ {0,3}#{1,6}(?=[ \t]|$)/
const DIVIDER=/^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/
export const MARKER=/^([ \t]*)([-*+•]|\d{1,9}[.)])([ \t]+)(\[[ xX]\][ \t]+)?/
const QUOTE=/^ {0,3}>/
const PICTURE=/^!\[[^\]]*\]\([^)\s]*\)[ \t]*$/
const RULE=/^[ \t]*\|?[ \t]*:?-+:?[ \t]*(\|[ \t]*:?-+:?[ \t]*)*\|?[ \t]*$/
const SHOW=/^#!(slides|play)[ \t]*$/
const blank=line=>/^[ \t]*$/.test(line)

export function kind(src) {
  const [first='',second='']=src.split(/\r\n|\n|\r/)
  if(FENCE.test(first))return 'code'
  if(HEADING.test(first))return 'heading'
  if(DIVIDER.test(first))return 'divider'
  if(first.includes('|')&&second.includes('|')&&RULE.test(second))return 'table'
  if(MARKER.test(first))return 'list'
  if(QUOTE.test(first))return 'quote'
  if(PICTURE.test(first))return 'picture'
  if(SHOW.test(first))return 'mode'
  return 'text'
}
export function split(text) {
  const lines=(text.match(/[^\r\n]*(?:\r\n|\n|\r)|[^\r\n]+$/g)||[]).map(line=>{
    const end=line.match(/(\r\n|\n|\r)$/)?.[0]||''
    return {body:line.slice(0,line.length-end.length),end}
  })
  const body=i=>lines[i]?.body??''
  // A leading byte order mark stays in front of the first block.
  const clean=i=>i?body(i):body(0).replace(/^\uFEFF/,'')
  let i=0,lead=''
  if(body(0).startsWith('\uFEFF'))lead='\uFEFF'
  while(i<lines.length&&blank(clean(i))){
    lead+=(i?lines[i].body:clean(i))+lines[i].end
    i++
  }
  const starts=n=>FENCE.test(body(n))||HEADING.test(body(n))||DIVIDER.test(body(n))||MARKER.test(body(n))
    ||QUOTE.test(body(n))||PICTURE.test(body(n))||(body(n).includes('|')&&body(n+1).includes('|')&&RULE.test(body(n+1)))
  const blocks=[]
  while(i<lines.length){
    const from=i,first=clean(i)
    const type=kind(first+'\n'+body(i+1))
    i++
    if(type==='code'){
      const mark=first.match(FENCE)[1]
      const closes=new RegExp('^ {0,3}'+mark[0]+'{'+mark.length+',}[ \\t]*$')
      while(i<lines.length&&!closes.test(body(i)))i++
      if(i<lines.length)i++
    }else if(type==='table'){
      while(i<lines.length&&body(i).includes('|')&&!blank(body(i)))i++
    }else if(type==='list'){
      while(i<lines.length&&/^[ \t]+\S/.test(body(i))&&!MARKER.test(body(i))&&!FENCE.test(body(i)))i++
    }else if(type==='quote'){
      while(i<lines.length&&QUOTE.test(body(i)))i++
    }else if(type==='text'){
      while(i<lines.length&&!blank(body(i))&&!starts(i))i++
    }
    const part=lines.slice(from,i)
    let src=part.map((line,n)=>(n||from?line.body:clean(from))+(n<part.length-1?line.end:'')).join('')
    let gap=part.at(-1).end
    while(i<lines.length&&blank(body(i))){
      gap+=lines[i].body+lines[i].end
      i++
    }
    blocks.push({src,gap})
  }
  return {lead,blocks}
}
export const join=doc=>doc.lead+doc.blocks.map(block=>block.src+block.gap).join('')

const INLINE=/\\([\\\x60*_[\]()#+\-.!~>|])|(\x60+)([^\x60]|[^\x60][\s\S]*?[^\x60])\2(?!\x60)|!\[([^\]\n]*)\]\(([^)\s]+)\)|\[([^\]\n]+)\]\(([^)\s]+)\)|\*\*(?=\S)([\s\S]*?\S)\*\*|__(?=\S)([\s\S]*?\S)__(?![\p{L}\p{N}])|~~(?=\S)([\s\S]*?\S)~~|\*(?=[^\s*])([\s\S]*?[^\s*])\*|(?<![\p{L}\p{N}_])_(?=[^\s_])([\s\S]*?[^\s_])_(?![\p{L}\p{N}_])|(https?:\/\/[^\s<>"\x60]+)/gu

/** `hooks.link(url,label)` and `hooks.picture(address,words)` decide what leaves the page. */
export function inline(text,hooks={}) {
  let html='',at=0
  const link=(url,label)=>hooks.link?hooks.link(url,label):h(label??url)
  for(const m of text.matchAll(INLINE)){
    html+=h(text.slice(at,m.index))
    at=m.index+m[0].length
    const [,escaped,,code,words,address,label,url,bold,strong,struck,star,under,bare]=m
    if(escaped!==undefined)html+=h(escaped)
    else if(code!==undefined)html+='<code>'+h(code)+'</code>'
    else if(address!==undefined)html+=hooks.picture?hooks.picture(address,words):h(words)
    else if(url!==undefined){
      const page=url.match(/^mercury:page\/([\w-]+)$/)
      html+=page?`<button type="button" class="link" data-cmd="preview" data-key="${h(page[1])}">${h(label)}</button>`:
        /^(https?:|mailto:)/i.test(url)?link(url,label):h(m[0])
    }else if(bold!==undefined||strong!==undefined)html+='<strong>'+inline(bold??strong,hooks)+'</strong>'
    else if(struck!==undefined)html+='<s>'+inline(struck,hooks)+'</s>'
    else if(star!==undefined||under!==undefined)html+='<em>'+inline(star??under,hooks)+'</em>'
    else{
      const clean=bare.replace(/[.,?!;:)\]]+$/,'')
      html+=link(clean)+h(bare.slice(clean.length))
    }
  }
  return html+h(text.slice(at))
}
const rows=line=>line.trim().replace(/^\|/,'').replace(/(?<!\\)\|$/,'').split(/(?<!\\)\|/).map(cell=>cell.trim().replaceAll('\\|','|'))

function item(src,hooks) {
  const [first,...rest]=src.split(/\r\n|\n|\r/)
  const m=first.match(MARKER)
  const text=[first.slice(m[0].length),...rest.map(line=>line.trim())].join('\n')
  const depth=Math.min(Math.floor(m[1].replaceAll('\t','  ').length/2),6)
  const style=depth?` style="margin-left:${depth*1.4}em"`:''
  if(!m[4])return `<li${style}>${inline(text,hooks)}</li>`
  const done=/x/i.test(m[4])
  return `<li class="task"${style}><span role="img" aria-label="${done?'Done':'To do'}">${done?'\u2611':'\u2610'}</span> ${inline(text,hooks)}</li>`
}
export function renderBlock(src,hooks={}) {
  const lines=src.split(/\r\n|\n|\r/),type=kind(src)
  if(type==='code'){
    const mark=lines[0].match(FENCE)[1]
    const closed=lines.length>1&&lines.at(-1).trim().startsWith(mark)
    const lang=lines[0].trim().slice(mark.length).trim(),body=lines.slice(1,closed?-1:undefined).join('\n')
    return hooks.fenced?.(lang,body)??'<pre>'+h(body)+'</pre>'
  }
  if(type==='heading'){
    const level=src.trimStart().indexOf(' ')
    const n=level<0?src.trim().length:level
    return `<h${n}>${inline(src.trim().slice(n).trim(),hooks)}</h${n}>`+(lines.length>1?'<p>'+inline(lines.slice(1).join('\n'),hooks)+'</p>':'')
  }
  if(type==='divider')return '<hr>'
  if(type==='table'){
    const line=(row,tag,width)=>'<tr>'+Array.from({length:width},(_,n)=>`<${tag}>${inline(row[n]||'',hooks)}</${tag}>`).join('')+'</tr>'
    const head=rows(lines[0])
    return '<div class="word-table" role="region" aria-label="Table" tabindex="0"><table><thead>'+line(head,'th',head.length)+
      '</thead><tbody>'+lines.slice(2).map(row=>line(rows(row),'td',head.length)).join('')+'</tbody></table></div>'
  }
  if(type==='list'){
    const tag=/^\s*\d/.test(lines[0])?`ol start="${parseInt(lines[0],10)}"`:'ul'
    return `<${tag}>${item(src,hooks)}</${tag.slice(0,2)}>`
  }
  if(type==='quote')return '<blockquote><p>'+inline(lines.map(line=>line.replace(/^ {0,3}> ?/,'')).join('\n'),hooks)+'</p></blockquote>'
  if(!src.trim())return '<p><br></p>'
  return '<p>'+inline(src,hooks)+'</p>'
}
/** A whole text for reading. Neighbouring list items share one list. */
export function render(text,hooks={}) {
  let html='',list='',items=''
  const close=()=>{
    if(list)html+=`<${list}>${items}</${list.slice(0,2)}>`
    list=items=''
  }
  for(const {src} of split(text).blocks){
    if(kind(src)==='list'){
      const tag=/^\s*\d/.test(src)?'ol':'ul'
      if(tag!==list.slice(0,2)&&!/^[ \t]/.test(src))close()
      list||=tag==='ol'?`ol start="${parseInt(src,10)}"`:'ul'
      items+=item(src,hooks)
    }else{
      close()
      html+=renderBlock(src,hooks)
    }
  }
  close()
  return html
}

// Pasted pages from a browser or a word processor. The parsed document is inert: no script in it
// runs and nothing in it is loaded. Headings, lists, links and tables are kept, the rest is dropped.
const DROPPED=new Set(['SCRIPT','STYLE','HEAD','META','TITLE','LINK','NOSCRIPT','TEMPLATE','IFRAME','OBJECT','EMBED','SVG','IMG','BUTTON','SELECT','TEXTAREA'])
const BLOCKS=new Set(['P','DIV','H1','H2','H3','H4','H5','H6','UL','OL','LI','TABLE','PRE','BLOCKQUOTE','HR','SECTION','ARTICLE','HEADER','FOOTER','MAIN','ASIDE','NAV','FIGURE','BODY','THEAD','TBODY','TR','CENTER','FORM','DL','DT','DD'])
const tagOf=node=>node.nodeName.toUpperCase()
const isBlock=node=>node.nodeType===1&&(BLOCKS.has(tagOf(node))||[...node.children].some(isBlock))
const ignored=node=>/mso-list:\s*ignore/i.test(node.getAttribute?.('style')||'')

function words(node) {
  if(node.nodeType===3)return node.nodeValue.replace(/[ \t\r\n]+/g,' ')
  if(node.nodeType!==1||DROPPED.has(tagOf(node))||ignored(node))return ''
  const tag=tagOf(node),style=node.getAttribute('style')||''
  if(tag==='BR')return '\n'
  const inner=[...node.childNodes].map(words).join('')
  const wrap=mark=>{
    const m=inner.match(/^(\s*)([\s\S]*?)(\s*)$/)
    return m[2]?m[1]+mark+m[2]+mark+m[3]:inner
  }
  if((tag==='B'||tag==='STRONG')&&!/font-weight:\s*(normal|400)/i.test(style))return wrap('**')
  if(tag==='I'||tag==='EM')return wrap('*')
  if(tag==='S'||tag==='DEL')return wrap('~~')
  if(tag==='CODE')return wrap('\x60')
  if(tag==='A'){
    const href=node.getAttribute('href')||''
    if(/^(https?:|mailto:)/i.test(href)&&inner.trim())
      return `[${inner.trim().replace(/[[\]]/g,'')}](${href.replace(/\s/g,'%20').replace(/\(/g,'%28').replace(/\)/g,'%29')})`
  }
  return inner
}
const tidy=text=>text.split('\n').map(line=>line.trim()).join('\n').trim()

function listLines(list,depth,out) {
  let n=Number(list.getAttribute('start'))||1
  for(const child of list.children){
    if(/^[UO]L$/.test(tagOf(child))){listLines(child,depth+1,out);continue}
    const own=[...child.childNodes].filter(c=>!(c.nodeType===1&&/^[UO]L$/.test(tagOf(c))))
    const box=child.querySelector(':scope input[type=checkbox], :scope > p > input[type=checkbox]')
    const text=tidy(own.map(words).join('')).replace(/\n+/g,' ')
    const marker=tagOf(list)==='OL'?n++ +'.':'-'
    if(text)out.push('  '.repeat(depth)+marker+' '+(box?box.hasAttribute('checked')?'[x] ':'[ ] ':'')+text)
    for(const inner of child.children)if(/^[UO]L$/.test(tagOf(inner)))listLines(inner,depth+1,out)
  }
}
function tableLines(table) {
  const all=[...table.querySelectorAll('tr')].filter(row=>row.closest('table')===table)
  const grid=all.map(row=>[...row.children].map(cell=>tidy(words(cell)).replace(/\n+/g,' ').replaceAll('|','\\|')))
  const width=Math.max(0,...grid.map(row=>row.length))
  if(!width)return ''
  const line=row=>'| '+Array.from({length:width},(_,i)=>row[i]||'').join(' | ')+' |'
  return [line(grid[0]),'|'+' --- |'.repeat(width),...grid.slice(1).map(line)].join('\n')
}
export function fromHtml(html) {
  const doc=new DOMParser().parseFromString(html,'text/html')
  const out=[]
  let run='',listed=false
  const add=(block,isItem=false)=>{
    if(!block)return
    if(isItem&&listed)out[out.length-1]+='\n'+block
    else out.push(block)
    listed=isItem
  }
  const flush=()=>{
    add(tidy(run))
    run=''
  }
  function walk(node) {
    for(const child of node.childNodes){
      if(child.nodeType===1&&DROPPED.has(tagOf(child)))continue
      if(!isBlock(child)){run+=words(child);continue}
      flush()
      const tag=tagOf(child)
      if(/^H[1-6]$/.test(tag)){
        const text=tidy(words(child)).replace(/\n+/g,' ').replace(/^\*\*(.*)\*\*$/,'$1')
        add(text&&'#'.repeat(+tag[1])+' '+text)
      }else if(tag==='UL'||tag==='OL'){
        const lines=[]
        listLines(child,0,lines)
        add(lines.join('\n'))
      }else if(tag==='TABLE')add(tableLines(child))
      else if(tag==='PRE')add('\x60\x60\x60\n'+child.textContent.replace(/\n$/,'')+'\n\x60\x60\x60')
      else if(tag==='HR')add('---')
      else if(tag==='BLOCKQUOTE')add(tidy(words(child)).split('\n').filter(Boolean).map(line=>'> '+line).join('\n'))
      else if(/MsoList/.test(child.className)){
        const text=tidy(words(child)).replace(/^[•·▪o§-]\s+/,'')
        add(text&&'- '+text,true)
      }else{
        walk(child)
        flush()
      }
    }
  }
  walk(doc.body)
  flush()
  return out.join('\n\n')
}
/** Whether pasted HTML holds anything the plain text would lose. */
export const worthKeeping=html=>/<(h[1-6]|ul|ol|table|a\s[^>]*href|b|strong|em|i|pre|blockquote)\b|MsoList/i.test(html)
