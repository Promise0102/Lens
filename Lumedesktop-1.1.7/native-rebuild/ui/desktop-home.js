import {t} from './localization.js';
import {escapeHTML as h} from './dom.js';
import {islandTimePill} from './island-time.js';
import {dockSummary} from './dock.js';
import {compactWidgets} from './compact-widgets.js';

const order=['dock','dynamicIsland','taskbar','systemGlass','widgets','icons','organizer','middleClose','mifi','link','clipboard','bongoCat'];
export function homeModules(modules) {
  const rank=id=>order.includes(id)?order.indexOf(id):order.length;
  return modules.filter(item=>!item.hidden).sort((a,b)=>rank(a.id)-rank(b.id));
}

const artwork={
  taskbar: ['#46caff','#2863ea','<rect x="7" y="11" width="50" height="42" rx="7.5" fill="#fff" fill-opacity=".30" stroke="#ffffff" stroke-opacity=".90" stroke-width="2.6"/><path d="M7 37h50v8q0 8 -8 8H15q-8 0-8-8Z" fill="#fff"/><path d="M20 45h2m8 0h4m8 0h2" stroke="#3d87f4" stroke-linecap="round" stroke-width="4.5"/>'],
  systemGlass: ['#62e3dc','#168ea7','<rect x="13" y="9" width="34" height="35" transform="rotate(-13 30 26)" fill="#ccfff7" fill-opacity=".72" stroke="#f2ffff" stroke-width="1.5" rx="6"/><rect x="21" y="21" width="35" height="35" fill="#29aaa9" fill-opacity=".45" stroke="#fff" stroke-opacity=".94" stroke-width="2" rx="6"/><path d="M29 29h18m-18 7h9" stroke="#fff" stroke-linecap="round" stroke-width="2.4"/>'],
  widgets: ['#a78dff','#7253da','<rect x="9" y="9" width="19" height="20" rx="5.5"/><rect x="35" y="9" width="20" height="20" rx="5.5" fill-opacity=".67"/><rect x="9" y="35" width="19" height="20" rx="5.5" fill-opacity=".67"/><rect x="35" y="35" width="20" height="20" rx="5.5"/>'],
  icons: ['#f9938f','#dc4576','<path d="M5.5 32S14 15.5 32 15.5 58.5 32 58.5 32 50 48.5 32 48.5 5.5 32 5.5 32Z" fill="none" stroke="#fff" stroke-width="3.8" stroke-linejoin="round"/><circle cx="32" cy="32" r="8" fill="none" stroke="#fff" stroke-width="4"/><path d="M12 10L53 51" stroke="#ec6786" stroke-width="8"/><path d="M11 11L53 53" stroke="#fff" stroke-width="4.5" stroke-linecap="round"/>'],
  organizer: ['#ffd367','#ee8c18','<path d="M6 19q0-6 6-6h11q3 0 5 3l3 3h20q6 0 6 6v22q0 6-6 6H12q-6 0-6-6Z" fill="#fff3ce" fill-opacity=".75"/><rect x="10" y="23" width="44" height="24" rx="4" fill="#e89921"/><path d="M6.4 34q-.4-6 5-6H53q6 0 5 7l-2 13q-.5 5-6 5H14q-5 0-6-5Z" fill="#fff"/>'],
  middleClose: ['#8596fa','#445dd9','<rect x="14" y="6" height="52" width="36" rx="18" fill="white"/><path d="M32 6v23m-18 1h36" stroke-width="2.1" stroke="#7183ea"/><rect x="27" y="11" width="10" height="16" rx="5" fill="#5a72e2" stroke="#ffffff" stroke-width="2.3"/>'],
  mifi: ['#42d3e8','#247be0','<g fill="none" stroke="#fff" stroke-width="5.3" stroke-linecap="round"><path d="M7 24Q32 3 57 24"/><path d="M15 33q17-14 34 0"/><path d="M23.5 42q8.5-7 17 0"/></g><circle cx="32" cy="50" r="4.2"/>'],
  link: ['#5bd8ae','#11977c','<g fill="none" stroke="white" stroke-width="5" stroke-linecap="round"><path d="M31 20h13a12 12 0 0 1 0 24h-1" transform="rotate(-45 32 32)"/><path d="M33 44H20a12 12 0 0 1 0-24h1" transform="rotate(-45 32 32)"/><path d="M24 40l16-16"/></g>'],
  bongoCat: ['#ffb674','#dd6d59','<ellipse cx="13.4" cy="27" rx="5.2" ry="7.3" transform="rotate(-27 13.4 27)"/><ellipse cx="50.6" cy="27" rx="5.2" ry="7.3" transform="rotate(27 50.6 27)"/><ellipse cx="25" cy="17.5" rx="5.4" ry="7.6" transform="rotate(-14 25 17.5)"/><ellipse cx="39" cy="17.5" rx="5.4" ry="7.6" transform="rotate(14 39 17.5)"/><path d="M32 28c6 0 9 5 14 10 7 7 4 16-3 16-4 0-8-3-11-3s-7 3-11 3c-7 0-10-9-3-16 5-5 8-10 14-10Z"/>'],
  clipboard: ['#bd93fe','#7748bf','<rect x="13" y="11" width="38" height="45" rx="7" fill="white" fill-opacity=".87"/><rect x="22" y="6" width="20" height="12" rx="5" stroke="#aa7ded" stroke-width="2.5"/><path d="M22 29H42M22 37H42M22 45H34" stroke="#9868dd" stroke-linecap="round" stroke-width="3.2"/>'],
};

export function homeIcon(id) {
  if(!artwork[id])return '';
  const [a,b,drawing]=artwork[id];
  return '<span aria-hidden="true" class="home-icon" style="--light:'+a+';--dark:'+b+'"><svg viewBox="0 0 64 64" fill="white">'+drawing+'</svg></span>';
}

export function homeDescription(id,state,fallback) {
  switch(id){
    case 'dock':return dockSummary(state.dock);
    case 'dynamicIsland':{
      const p=state.dynamicIsland;
      const shape=p.shape==='standard'?t('标准形态','Standard'):t('胶囊形态','Capsule');
      const features=p.leftWidget||p.rightWidget?t('收起态组件','Compact widgets'):
        p.compactTimeEnabled===false?t('黑色短条与单行歌词','Plain bar and single-line lyrics'):
        [p.compactFace!==6&&t('表情','Expression'),p.compactTimeFont!==6&&t('时钟','Clock'),t('滚动歌词','Lyrics')].filter(Boolean).join(t('、',', '));
      return shape+'  ·  '+features;
    }
    case 'taskbar':return t('透明背景与自动隐藏','Transparency and auto-hide');
    case 'systemGlass':return t('为系统窗口添加玻璃效果','Glass effects for system windows');
    case 'widgets':return t('添加时钟、日历与天气等组件','Clocks, calendars, weather and more');
    case 'icons':return t('双击桌面即可隐藏或显示图标','Double-click to hide or show icons');
    case 'organizer':return t('分类整理快捷方式和文件','Group shortcuts and files');
    case 'middleClose':return t('中键点击任务栏或 Dock 图标','On taskbar or Dock icons');
    case 'mifi':return t('网络状态、温度与短信','Network, temperature and SMS');
    case 'link':return t('互传文件和剪贴板','Share files and clipboard');
    case 'clipboard':return t('长按 Ctrl+V 查看历史','Hold Ctrl+V to pick a clip');
    default:return fallback;
  }
}

// Illustrate with bundled artwork. The host deliberately exposes no app paths.
const dockIcons=['dock/launchpad','icons/island-expanded/clock','icons/island-expanded/calendar-weather','icons/island-expanded/todos',
  'icons/island-expanded/music','icons/island-expanded/countdown','lume-prism','icons/island-expanded/system','dock/system-tray','dock/control-center'];
function dockRail(){
  return '<span class="home-rail">'+dockIcons.map((icon,i)=>
    '<span><img alt="" draggable="false" src="./assets/'+icon+(i===5?'.svg':'.png')+'"></span>').join('')+'</span>';
}
const islandStyle=p=>[p.compactTimeEnabled,p.compactFace,p.compactTimeFont,p.leftWidget,p.rightWidget].join('/');
function islandSample(p) {
  if(!p.leftWidget&&!p.rightWidget)return islandTimePill(p);
  const chips=[p.leftWidget,p.rightWidget].filter(id=>id&&compactWidgets[id]).map(id=>{
    const [image,zh,en]=compactWidgets[id];
    return '<span><img alt="" src="./assets/icons/island-compact/'+image+'.png">'+h(t(zh,en))+'</span>';
  });
  return '<span class="home-chips">'+chips.join('')+'</span>';
}
export function homePreview(id,state) {
  if(id!=='dock'&&id!=='dynamicIsland')return '';
  const body=id==='dock'?dockRail():islandSample(state.dynamicIsland);
  const style=id==='dynamicIsland'?' data-sample="'+h(islandStyle(state.dynamicIsland))+'"':'';
  return '<span aria-hidden="true" class="home-preview"'+style+'>'+body+'</span>';
}

// Update just the illustration and caption on a host snapshot; keep focus, switches and scroll.
export function syncHomePreview(root,id,state) {
  const card=root.querySelector('.home-surface [data-module="'+id+'"]');
  if(!card)return;
  const description=card.querySelector('.Description');
  const next=homeDescription(id,state);
  if(description.textContent!==next)description.textContent=next;
  if(id==='dynamicIsland'){
    const preview=card.querySelector('.home-preview');
    const key=islandStyle(state.dynamicIsland);
    if(preview.dataset.sample!==key){
      preview.dataset.sample=key;
      preview.innerHTML=islandSample(state.dynamicIsland);
    }
  }else if(card.dataset.material!==state.dock.material)card.dataset.material=state.dock.material;
}
