import {t} from './localization.js';
import {toggle} from './dom.js';
import {islandTimeModel as model} from './home-model.js';

const {defaults,allowed,groups,glyphs}=model;
const [faces,fonts]=groups;
export const timeControls=(p,pending=false)=>model.controls[Number(p.compactTimeEnabled!==false)][Number(!!pending)];
const keys=Object.keys(defaults);
export const timeKeyCount=m=>keys.filter(key=>Object.hasOwn(m,key)).length;
export const validTimeValue=(key,value)=>typeof key==="string"&&Object.hasOwn(allowed,key)&&allowed[key].includes(value);
export const validTimeChoices=m=>keys.every(key=>!Object.hasOwn(m,key)||validTimeValue(key,m[key]));
export const timeSelection=(p,key,value)=>groups.some(g=>g.key===key)&&validTimeValue(key,value)&&(p[key]??defaults[key])!==value;
const selected=(p,group)=>group.choices[p[group.key]??defaults[group.key]];
export const timeShowsFace=p=>!!selected(p,faces)?.sample;
export const timeShowsClock=p=>!!selected(p,fonts)?.sample;

const noneIcon='<svg width="26" height="26" viewBox="0 0 24 24" stroke="#adb6ca" stroke-width="1.6" fill="none"><circle cx="12" cy="12" r="9"/><path d="M5.6 5.6 18.4 18.4"/></svg>';

const eyes={
  normal:'<rect x="-3" y="-5.5" width="6" height="11" rx="3"/>',
  wink:'<path d="M4 -3L-4 0L4 3" stroke="currentColor" stroke-width="2" fill="none"/>',
  star:'<path fill="#ffd887" d="M0 -7L2 -2L7 0L2 2L0 7L-2 2L-7 0L-2 -2Z"/>',
  heart:'<path fill="#ffa3bd" d="M0 6L-5 1C-10 -4 -3 -8 0 -4C3 -8 10 -4 5 1Z"/>',
  sleep:'<rect x="-5" y="1" width="10" height="2" rx="1" fill="#cfc6ff"/>'
};
const sides={
  ears:'<path d="M18 -6L24 -12L25 -4Z" fill="#ffd0df"/><path d="M21 2L27 1M21 5L27 6" stroke="#ffa3bd" stroke-width="1.3"/>',
  blush:'<path d="M22 3V6M25 3V6" stroke="#ffa3bd" stroke-linecap="round" stroke-width="2"/>',
  plain:''
};
const mouths={
  smile:'<path d="M-5 2Q0 9 5 2" stroke="currentColor" stroke-width="2" fill="none"/>',
  cat:'<path d="M-7 1Q-4 8 0 2Q4 8 7 1" stroke="currentColor" stroke-width="2" fill="none"/>',
  sleep:'<circle cy="4" r="2"/><text x="20" y="-5" font-size="10" fill="#cfc6ff">z</text>'
};
function face(id){
  const style=faces.choices[id]?.sample;
  if(!style)return '';
  const halves=style.eyes.map((eye,index)=>`<g transform="scale(${index?1:-1} 1)">
    <g transform="translate(15 -1.6)">${eyes[eye]}</g>
    ${sides[style.side]}
  </g>`).join('');
  return `<svg class="island-time-face" aria-hidden="true" viewBox="-32 -15 64 30" fill="currentColor">${halves}${mouths[style.mouth]}</svg>`;
}

// Only position the generated SVG strokes. Cache the bounded digit/slot set.
const paths=new Map();
function digits(id,stamp){
  const sample=fonts.choices[id]?.sample;
  if(!sample)return '';
  if(sample==='text')return `<span class="island-time-digits" data-font="${id}">${stamp}</span>`;
  const font=glyphs[sample];
  const path=glyphs.offsets.map((x,i)=>{
    const char=stamp[i],key=`${id}/${x}/${char}`;
    if(!paths.has(key)){
      const shape=char===':'?glyphs.colon:font.paths[char];
      paths.set(key,shape.replace(/([MH])([\d.]+)/g,(_,cmd,n)=>cmd+(x+Number(n))));
    }
    return paths.get(key);
  }).join('');
  return `<svg class="island-time-digits" aria-hidden="true" viewBox="0 0 47 10"><path d="${path}" stroke="currentColor" stroke-width="${font.width}" fill="none"/></svg>`;
}
function clock(p,now=new Date()){
  if(!timeShowsClock(p))return '';
  const hr=now.getHours(),min=now.getMinutes();
  const stamp=[hr,min,now.getSeconds()].map(n=>String(n).padStart(2,'0')).join(':');
  return `<svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="10" cy="10" r="8" fill="none" stroke="#d4d0ff" stroke-width="1.6"/>
    <g stroke="currentColor" stroke-linecap="round" stroke-width="1.5"><path d="M10 10V6.5" transform="rotate(${hr*30+min/2} 10 10)"/><path d="M10 10V4.5" transform="rotate(${min*6} 10 10)"/></g></svg>${digits(p.compactTimeFont??defaults.compactTimeFont,stamp)}`;
}
const previewStyle=p=>`${p.compactFace??defaults.compactFace}/${p.compactTimeFont??defaults.compactTimeFont}`;
function preview(p){
  return `<span data-time-face>${face(p.compactFace??defaults.compactFace)}</span><span data-time-clock>${clock(p)}</span>`;
}
export function islandTimePill(p){
  return `<span class="island-time-pill" data-enabled="${timeControls(p).enabled}">
    <span class="island-time-content" data-style="${previewStyle(p)}">${preview(p)}</span>
  </span>`;
}
export function islandTime(p,disabled){
  const {enabled,choicesDisabled,toggleDisabled}=timeControls(p,disabled);
  const label=t('显示表情和时间','Show expression and time');
  const group=({key,label:title,choices})=>`<section class="island-settings__section"><h2 id="${key}-label">${t(...title)}</h2>
    <div class="island-time-grid" role="group" aria-labelledby="${key}-label">
    ${choices.map(({label:[zh,en],sample},i)=>`<button type="button" class="island-style-card" data-island-time="${key}" data-value="${i}"
      aria-pressed="${(p[key]??defaults[key])===i}" ${choicesDisabled?'disabled':''}>
      <span class="island-time-sample" aria-hidden="true">${!sample?noneIcon:key===faces.key?face(i):digits(i,'12:08:36')}</span>
      <span class="island-style-card__caption"><span>${t(zh,en)}</span><span class="island-style-card__check" aria-hidden="true">✓</span></span>
    </button>`).join('')}</div></section>`;
  return `<div class="island-settings island-time" data-island-time-panel>
    <header class="island-time-header">
      <h1 class="settings-component-title">${t('时间','Time')}</h1>
      <label>${label}${toggle(enabled,label,'dynamicIsland-compactTimeEnabled',toggleDisabled,true)}</label>
    </header>
    <div class="island-time-demo" role="img" aria-label="${t('收起时的灵动岛预览','Compact island preview')}">
      ${islandTimePill(p)}
    </div>
    ${groups.map(group).join('\n    ')}
  </div>`;
}
export function updateIslandTime(root,p){
  const display=root.querySelector('[data-time-clock]');
  if(display)display.innerHTML=clock(p);
}
export function syncIslandTime(root,p,syncBusy){
  const panel=root.querySelector('[data-island-time-panel]');
  if(!panel)return;
  panel.querySelectorAll('[data-island-time]').forEach(button=>{
    button.setAttribute('aria-pressed',String((p[button.dataset.islandTime]??defaults[button.dataset.islandTime])===Number(button.dataset.value)));
    syncBusy(button);
  });
  const pill=panel.querySelector('.island-time-pill');
  const content=pill.firstElementChild;
  // Keep the same glyphs throughout a switch, including repeated host snapshots.
  pill.dataset.enabled=String(timeControls(p).enabled);
  const style=previewStyle(p);
  if(content.dataset.style!==style){
    content.dataset.style=style;
    content.innerHTML=preview(p);
  }
}
