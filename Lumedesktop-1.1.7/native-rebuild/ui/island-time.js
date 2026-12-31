import {t} from './localization.js';
import {toggle} from './dom.js';

// Ordinals match IslandFace and IslandTimeFont in the native context menu.
const none=6;
const faces=[['微笑','Smile'],['眨眼','Wink'],['小猫','Cat'],['星星眼','Stars'],['爱心眼','Hearts'],['困困脸','Sleepy'],['无','None']];
const fonts=[['默认','Default'],['等宽','Mono'],['圆体','Rounded'],['经典衬线','Serif'],['电子钟','Digital'],['像素','Pixel'],['无','None']];
const noneIcon='<svg width="26" height="26" viewBox="0 0 24 24" stroke="#adb6ca" stroke-width="1.6" fill="none"><circle cx="12" cy="12" r="9"/><path d="M5.6 5.6 18.4 18.4"/></svg>';

function face(id){
  if(id===none)return '';
  const eye=side=>id===1&&side>0?'<path d="M4 -3L-4 0L4 3" stroke="currentColor" stroke-width="2" fill="none"/>':
    id===3?'<path fill="#ffd887" d="M0 -7L2 -2L7 0L2 2L0 7L-2 2L-7 0L-2 -2Z"/>':
    id===4?'<path fill="#ffa3bd" d="M0 6L-5 1C-10 -4 -3 -8 0 -4C3 -8 10 -4 5 1Z"/>':
    id===5?'<rect x="-5" y="1" width="10" height="2" rx="1" fill="#cfc6ff"/>':
    '<rect x="-3" y="-5.5" width="6" height="11" rx="3"/>';
  const sides=[-1,1].map(side=>`<g transform="scale(${side} 1)">
    <g transform="translate(15 -1.6)">${eye(side)}</g>
    ${id===2?'<path d="M18 -6L24 -12L25 -4Z" fill="#ffd0df"/><path d="M21 2L27 1M21 5L27 6" stroke="#ffa3bd" stroke-width="1.3"/>':
      id<4?'<path d="M22 3V6M25 3V6" stroke="#ffa3bd" stroke-linecap="round" stroke-width="2"/>':''}
  </g>`).join('');
  const mouth=id===5?'<circle cy="4" r="2"/><text x="20" y="-5" font-size="10" fill="#cfc6ff">z</text>':
    `<path d="${id===2?'M-7 1Q-4 8 0 2Q4 8 7 1':'M-5 2Q0 9 5 2'}" stroke="currentColor" stroke-width="2" fill="none"/>`;
  return `<svg class="island-time-face" aria-hidden="true" viewBox="-32 -15 64 30" fill="currentColor">${sides}${mouth}</svg>`;
}

// The two drawn faces use the same digit masks as island_clock_card.h.
const rows=[
  [63,51,51,51,63],[12,28,12,12,63],[63,3,63,48,63],[63,3,31,3,63],[51,51,63,3,3],
  [63,48,63,3,63],[63,48,63,51,63],[63,3,6,12,12],[63,51,63,51,63],[63,51,63,3,63],
];
const segments=[63,6,91,79,102,109,125,7,127,111];
const strokes=['M.8 .5H5.2','M5.5 1V4.5','M5.5 5.5V9','M.8 9.5H5.2','M.5 5.5V9','M.5 1V4.5','M.8 5H5.2'];
function digits(id,stamp){
  if(id<4)return `<span class="island-time-digits" data-font="${id}">${stamp}</span>`;
  let x=0,path='';
  for(const char of stamp){
    if(char===':'){path+=`M${x+1} 2.5v1M${x+1} 6.5v1`;x+=3;continue;}
    if(id===4)path+=`M${x} 0`+strokes.map((line,i)=>segments[char]&(1<<i)?line.replace(/M([\d.]+)/,(_,n)=>'M'+(x+Number(n))).replace(/H([\d.]+)/,(_,n)=>'H'+(x+Number(n))):'').join('');
    else for(let y=0;y<10;y++)for(let col=0;col<6;col++)
      if(rows[char][y>>1]&(32>>col))path+=`M${x+col+.5} ${y+.08}v.84`;
    x+=7;
  }
  return `<svg class="island-time-digits" aria-hidden="true" viewBox="0 0 47 10"><path d="${path}" stroke="currentColor" stroke-width="${id===4?1:.84}" fill="none"/></svg>`;
}
function clock(p,now=new Date()){
  if(p.compactTimeFont===none)return '';
  const hr=now.getHours(),min=now.getMinutes();
  const stamp=[hr,min,now.getSeconds()].map(n=>String(n).padStart(2,'0')).join(':');
  return `<svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="10" cy="10" r="8" fill="none" stroke="#d4d0ff" stroke-width="1.6"/>
    <g stroke="currentColor" stroke-linecap="round" stroke-width="1.5"><path d="M10 10V6.5" transform="rotate(${hr*30+min/2} 10 10)"/><path d="M10 10V4.5" transform="rotate(${min*6} 10 10)"/></g></svg>${digits(p.compactTimeFont??0,stamp)}`;
}
const previewStyle=p=>`${p.compactFace??0}/${p.compactTimeFont??0}`;
function preview(p){
  return `<span data-time-face>${face(p.compactFace??0)}</span><span data-time-clock>${clock(p)}</span>`;
}
export function islandTimePill(p){
  return `<span class="island-time-pill" data-enabled="${p.compactTimeEnabled!==false}">
    <span class="island-time-content" data-style="${previewStyle(p)}">${preview(p)}</span>
  </span>`;
}
export function islandTime(p,disabled){
  const enabled=p.compactTimeEnabled!==false;
  const label=t('显示表情和时间','Show expression and time');
  const group=(key,title,choices)=>`<section class="island-settings__section"><h2 id="${key}-label">${title}</h2>
    <div class="island-time-grid" role="group" aria-labelledby="${key}-label">
    ${choices.map(([zh,en],i)=>`<button type="button" class="island-style-card" data-island-time="${key}" data-value="${i}"
      aria-pressed="${(p[key]??0)===i}" ${disabled||!enabled?'disabled':''}>
      <span class="island-time-sample" aria-hidden="true">${i===none?noneIcon:key==='compactFace'?face(i):digits(i,'12:08:36')}</span>
      <span class="island-style-card__caption"><span>${t(zh,en)}</span><span class="island-style-card__check" aria-hidden="true">✓</span></span>
    </button>`).join('')}</div></section>`;
  return `<div class="island-settings island-time" data-island-time-panel>
    <header class="island-time-header">
      <h1 class="settings-component-title">${t('时间','Time')}</h1>
      <label>${label}${toggle(enabled,label,'dynamicIsland-compactTimeEnabled',disabled,true)}</label>
    </header>
    <div class="island-time-demo" role="img" aria-label="${t('收起时的灵动岛预览','Compact island preview')}">
      ${islandTimePill(p)}
    </div>
    ${group('compactFace',t('表情样式','Expression'),faces)}
    ${group('compactTimeFont',t('时间字体','Time font'),fonts)}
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
    button.setAttribute('aria-pressed',String((p[button.dataset.islandTime]??0)===Number(button.dataset.value)));
    syncBusy(button);
  });
  const pill=panel.querySelector('.island-time-pill');
  const content=pill.firstElementChild;
  // Keep the same glyphs throughout a switch, including repeated host snapshots.
  pill.dataset.enabled=String(p.compactTimeEnabled!==false);
  const style=previewStyle(p);
  if(content.dataset.style!==style){
    content.dataset.style=style;
    content.innerHTML=preview(p);
  }
}
