// Only preferences and the current source category cross the settings channel.
const exact=(value,keys)=>!!value&&typeof value==='object'&&!Array.isArray(value)&&
  Object.keys(value).length===keys.length&&keys.every(key=>Object.hasOwn(value,key));
const valid=(key,value)=>{
  switch(key) {
    case 'enabled': case 'fullscreen': case 'online': case 'localPlayer': return typeof value==='boolean';
    case 'fontSize': return Number.isInteger(value)&&value>=11&&value<=17;
    case 'offsetMs': return Number.isInteger(value)&&value>=-3000&&value<=3000;
    default:return false;
  }
};
export function validLyricCommand(action,fields={}) {
  if(action==='set')return exact(fields,['key','value'])&&valid(fields.key,fields.value);
  return ['snapshot','reset','preview','openFolder'].includes(action)&&exact(fields,[]);
}
const keys=['enabled','fullscreen','fontSize','offsetMs'];
export function validLyricState(value) {
  const fields=value&&Object.hasOwn(value,'localPlayer')?[...keys,'online','localPlayer']:
    value&&Object.hasOwn(value,'online')?[...keys,'online']:keys;
  return exact(value,['version','type','error','source',...fields])&&value.version===1&&value.type==='lyric-overlay-state'&&
    fields.every(key=>valid(key,value[key]))&&['','save','island','folder'].includes(value.error)&&
    ['off','waiting','local','live','preview','timing','online','searching','nomatch','offline'].includes(value.source);
}
