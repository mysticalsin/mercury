// What changed between an earlier version of a text and the current one, line by line, shown as words
// and not as their marks.
import {h} from './ui.js'
import {inline} from './markdown.js'

const MOST=4e6
/** `[sign, line]` pairs: '-' only in `before`, '+' only in `after`, ' ' in both. */
export function diff(before,after) {
  const a=before.split(/\r?\n/),b=after.split(/\r?\n/)
  let start=0,end=0
  while(start<a.length&&start<b.length&&a[start]===b[start])start++
  while(end<a.length-start&&end<b.length-start&&a.at(-1-end)===b.at(-1-end))end++
  const x=a.slice(start,a.length-end),y=b.slice(start,b.length-end)
  const same=lines=>lines.map(line=>[' ',line]),out=same(a.slice(0,start))
  if(x.length*y.length>MOST)out.push(...x.map(line=>['-',line]),...y.map(line=>['+',line]))
  else{
    // The longest run of lines both have, from the end.
    const longest=Array.from({length:x.length+1},()=>new Uint32Array(y.length+1))
    for(let i=x.length-1;i>=0;i--)for(let j=y.length-1;j>=0;j--)
      longest[i][j]=x[i]===y[j]?longest[i+1][j+1]+1:Math.max(longest[i+1][j],longest[i][j+1])
    for(let i=0,j=0;i<x.length||j<y.length;){
      if(i<x.length&&j<y.length&&x[i]===y[j]){out.push([' ',x[i]]);i++;j++}
      else if(j>=y.length||i<x.length&&longest[i+1][j]>=longest[i][j+1])out.push(['-',x[i++]])
      else out.push(['+',y[j++]])
    }
  }
  return out.concat(same(a.slice(a.length-end)))
}

function words(line) {
  // The line under the head of a table says nothing.
  if(line.includes('|')&&/^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(line))return ''
  const heading=line.match(/^ {0,3}#{1,6}\s+(.*)$/)
  if(heading)return '<strong>'+inline(heading[1])+'</strong>'
  if(/^\s*\|.*\|\s*$/.test(line))return inline(line.trim().slice(1,-1).split('|').map(cell=>cell.trim()).join(' \u00b7 '))
  return inline(line.replace(/^\s*>\s?/,'').replace(/^(\s*)[-*+]\s+\[([ xX])\]\s+/,(_,space,mark)=>space+(mark===' '?'\u2610 ':'\u2611 '))
    .replace(/^(\s*)[-*+]\s+/,'$1\u2022 '))
}
const LABEL={'-':['removed','\u2212','Only in this version'],'+':['added','+','Only in the current version']}
export function changes(before,after) {
  const lines=diff(before,after).map(([sign,line])=>[sign,words(line)]).filter(([,html])=>html)
  if(lines.every(([sign])=>sign===' '))return '<p class="muted">The words are the same as now.</p>'
  // A long stretch without changes is left out, apart from the lines around a change.
  const near=lines.map((_,i)=>lines.slice(Math.max(0,i-2),i+3).some(([sign])=>sign!==' '))
  let out='',skipped=0
  const skip=()=>{
    if(skipped)out+=`<p class="muted">${skipped} unchanged ${skipped===1?'line':'lines'}</p>`
    skipped=0
  }
  lines.forEach(([sign,html],i)=>{
    if(!near[i])return skipped++
    skip()
    if(sign===' ')return out+=`<p>${html}</p>`
    const [cls,mark,label]=LABEL[sign]
    // `del` and `ins` also tell a screen reader which is which.
    const tag=sign==='-'?'del':'ins'
    out+=`<p class="${cls}" title="${h(label)}"><span aria-hidden="true">${mark} </span><${tag}>${html}</${tag}></p>`
  })
  skip()
  return `<p class="muted">\u2212 marks what was in this version. + marks what is in the current one.</p><div class="version-changes">${out}</div>`
}
