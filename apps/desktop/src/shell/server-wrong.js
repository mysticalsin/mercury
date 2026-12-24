// Wrong passwords on a server, as the server keeps them: one line for each account and hour.
import {clock,date} from './ui.js'

export const wrongLine=({hour,times})=>(times===1?'1 wrong password':times+' wrong passwords')+
  ' on '+date(hour)+', in the hour from '+clock(hour)

/** The latest hour, and how many more there were before it. */
export function wrongSummary(lines=[]){
  if(!lines.length)return ''
  const more=lines.length-1
  return wrongLine(lines[0])+(more?' (and '+(more===1?'1 earlier hour':more+' earlier hours')+')':'')
}
