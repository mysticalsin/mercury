// A line that reports fast work changes at a pace that can be read.
const PACE=1500
const shown=new Map()
let waiting
export function paced(key,text,redraw,now=Date.now()) {
  const held=shown.get(key)
  if(!held||held.text===text||now-held.at>=PACE){
    if(held?.text!==text)shown.set(key,{text,at:now})
    return text
  }
  clearTimeout(waiting)
  waiting=setTimeout(redraw,PACE-(now-held.at))
  return held.text
}
