import {escapeHTML} from './dom.js';
import {t,getLanguage} from './localization.js';
import {expandedWidgets,islandCategoryIcon} from './expanded-widgets.js';
import {syncSettingsControlBusy} from './settings-frame.js';

// Thumbnails are bundled images rendered by the desktop component. Browsing
// styles never starts a live preview or changes the enabled widget layout.
const categories=[...([0,1,4,5,3,6].map(id=>expandedWidgets[id]))];
export const islandStyleWidgets=categories.map(([key])=>key);
const selectedWidget=state=>islandStyleWidgets.includes(state.islandStyleWidget)?state.islandStyleWidget:'clock';
const styles=widget=>widget==='clock'
  ? [['simple',t('简约时间','Simple clock'),'clock-simple'],['progress',t('时间进度','Time progress'),'clock-progress'],
    ['digital',t('数码时钟','Digital clock'),'clock-digital'],['date',t('大字日期','Time and date'),'clock-date'],
    ['flip',t('翻页时钟','Flip clock'),'clock-flip'],['pixel',t('像素时钟','Pixel clock'),'clock-pixel']]
  : widget==='calendar-weather'
    ? [['default',t('默认样式','Default style'),widget],['chinese-almanac',t('中华万年历','Chinese almanac'),'calendar-chinese-almanac']]
    : widget==='countdown'
      ? [['standard',t('简约倒数日','Simple countdown'),widget]]
    : [['default',t('默认样式','Default style'),widget]];
function categoryLabel(key){
  const [,zh,en]=categories.find(([name])=>name===key);
  return t(zh,en);
}
const busy=state=>['loading','saving'].includes(state.dynamicIslandStatus);
const chosenStyle=(state,widget)=>widget==='clock'?(state.dynamicIsland.clockStyle??'simple'):
  widget==='calendar-weather'?(state.dynamicIsland.calendarStyle??'default'):
    widget==='countdown'?'standard':'default';

function styleCards(state,widget) {
  return styles(widget).map(([id,name,asset])=>{
    const selected=chosenStyle(state,widget)===id;
    const action=widget==='clock'?`data-island-clock-style="${id}"`:
      widget==='calendar-weather'?`data-island-calendar-style="${id}"`:widget==='countdown'?`data-island-countdown-style="${id}"`:'';
    const alt=widget==='music'?t('音乐示例，林间来信，Lens','Sample track, Forest by Lens'):
      widget==='countdown'?t('新年示例，距离 2027 年 1 月 1 日还有 26 天','New Year sample, 26 days until January 1, 2027'):
      widget==='system'?t('外设电量示例，鼠标 76%，键盘 26%','Sample peripheral batteries, mouse 76%, keyboard 26%'):'';
    let image=`<img src="assets/island-styles/${asset}${getLanguage()==='en'?'-en':''}.png" alt="${escapeHTML(alt)}" draggable="false">`;
    if(widget==='music'){
      image+='<span class="island-style-bars" aria-hidden="true"><i></i><i></i><i></i><i></i><i></i></span>';
    }
    return `<button type="button" class="island-style-card" data-island-style-card="${id}" ${action} aria-pressed="${selected}" ${busy(state)?'disabled':''}>
      <span class="island-style-card__image">${image}</span>
      <span class="island-style-card__caption"><span>${name}</span><span class="island-style-card__check" aria-hidden="true">✓</span></span>
    </button>`;
  }).join('');
}

export function islandStyles(state) {
  const selected=selectedWidget(state);
  return `<section class="island-styles" data-island-styles aria-labelledby="island-styles-title">
    <h2 id="island-styles-title">${t('组件样式','Widget styles')}</h2>
    <div class="island-styles__body">
      <div class="island-styles__categories" role="group" aria-label="${t('选择组件','Choose widget')}">
        ${categories.map(([key,zh,en])=>`<button type="button" data-island-style-widget="${key}" aria-label="${t(zh,en)}" title="${t(zh,en)}" aria-pressed="${selected===key}">${islandCategoryIcon(key)}</button>`).join('')}
      </div>
      <div class="island-styles__content">
        <div class="island-style-heading">
          <h3 data-island-style-title>${categoryLabel(selected)}</h3>
          <button type="button" class="island-lyrics-link" data-tab="lyrics" data-lyrics-link${selected==='music'?'':' hidden'}>${t('滚动歌词','Scrolling lyrics')}<svg width="15" height="15" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3l5 5-5 5"/></svg></button>
        </div>
        <div class="island-styles__cards" data-island-style-cards="${selected}">${styleCards(state,selected)}</div>
      </div>
    </div>
  </section>`;
}

export function syncIslandStyles(root,state) {
  const section=root.querySelector('[data-island-styles]');if(!section)return;
  const selected=selectedWidget(state),cards=section.querySelector('[data-island-style-cards]');
  section.querySelector('[data-lyrics-link]').hidden=selected!=='music';
  section.querySelectorAll('[data-island-style-widget]').forEach(button=>button.setAttribute('aria-pressed',String(button.dataset.islandStyleWidget===selected)));
  if(cards.dataset.islandStyleCards!==selected){
    cards.dataset.islandStyleCards=selected;cards.innerHTML=styleCards(state,selected);
    section.querySelector('[data-island-style-title]').textContent=categoryLabel(selected);
  }
  cards.querySelectorAll('[data-island-style-card]').forEach(button=>{
    const chosen=button.dataset.islandStyleCard===chosenStyle(state,selected);
    button.setAttribute('aria-pressed',String(chosen));
    syncSettingsControlBusy(button,busy(state));
    button.toggleAttribute('data-island-pending',state.dynamicIslandStatus==='saving');
  });
}
