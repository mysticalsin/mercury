// Profile-zone calendar math. Activity durations stay on the monotonic clock.
let zone
let parts
export function useZone(value){
  const next=value==='Automatic'?undefined:value
  if(parts&&zone===next)return
  const opts={year:'numeric',month:'2-digit',day:'2-digit',hourCycle:'h23',hour:'2-digit',minute:'2-digit'}
  try{
    parts=new Intl.DateTimeFormat('en-CA',{...opts,timeZone:next})
    zone=next
  }catch{
    parts=new Intl.DateTimeFormat('en-CA',opts)
    zone=undefined
  }
}
useZone('Automatic')
export function local(stamp=Date.now()){
  const result={}
  for(const part of parts.formatToParts(stamp))if(part.type!=='literal')result[part.type]=+part.value
  return result
}
export function dayKey(stamp=Date.now()){
  const {year,month,day}=local(stamp)
  return Date.UTC(year,month-1,day)
}
export const minutes=stamp=>{
  const {hour,minute}=local(stamp)
  return hour*60+minute
}
export const tomorrowAtNine=()=>instant(dayKey()+33*3600_000)
// The first moment of a calendar day such as 2026-12-25, in the profile zone.
export const startOfDay=day=>instant(Date.parse(day))
function instant(target){
  let result=target
  // Convert the wall-clock time back to an instant, rechecking any DST shift.
  for(let i=0;i<3;i++)result+=target-(dayKey(result)+minutes(result)*60000)
  return result
}
export const date=(stamp,opts={month:'long',day:'numeric'})=>new Date(stamp).toLocaleDateString('en-US',{timeZone:zone,...opts})
// A calendar day such as 2026-12-25 in words, seen from today.
export function dayWords(day,today=dayKey()){
  const at=Date.parse(day)
  if(!Number.isFinite(at))return day
  const year=new Date(at).getUTCFullYear()===new Date(today).getUTCFullYear()?{}:{year:'numeric'}
  return {'-1':'Yesterday',0:'Today',1:'Tomorrow'}[(at-today)/864e5]||
    date(at,{weekday:'short',month:'short',day:'numeric',timeZone:'UTC',...year})
}
export const clock=stamp=>new Date(stamp).toLocaleTimeString('en-US',{timeZone:zone,hour:'numeric',minute:'2-digit'}).toLowerCase()
