import {escapeHTML as h,toggle} from './dom.js';
import {settingsFrame,settingsGroup,syncSettingsControlBusy,settingsReset,validScreenNames,settingsScreenName,settingsScreenButtons,syncSettingsScreens} from './settings-frame.js';
import {glassSettingsSection} from './glass-settings.js';
import {t} from './localization.js';
import {settingsRange,syncSettingsRange} from './settings-range.js';
import {shortcutFromEvent,shortcutLabel} from './radial.js';

import {dockModel as model} from './home-model.js';

// The control center at the Dock's right end (protocol key "systemTray"), paired with dock::SystemTrayAvailable.
const systemTrayAvailable=true;

const materials=()=>[['liquid-glass',t('液态玻璃','Liquid glass')],['frosted-glass',t('磨砂玻璃','Frosted glass')],['acrylic',t('亚克力材质','Acrylic')],['none',t('无材质','No material')]];
const {defaults,protocol,sliders}=model;
const {rules,required,allowUndefined,commands}=protocol;
const fields=Object.keys(rules);
export const dockAnimationDurationDefault=defaults.animationDuration;
export const dockReflectionDefaults={reflectionRatio:defaults.reflectionRatio,reflectionTransparency:defaults.reflectionTransparency};
export const dockSummonShortcutDefault=defaults.summonShortcutCode;
export const dockSummonModeDefault=defaults.summonMode;
export const validDockSummonMode=mode=>rules.summonMode.includes(mode);
const sequence=([min,max])=>Array.from({length:max-min+1},(_,i)=>min+i);
export const dockIconScales=sequence(rules.iconScale);
export const dockPositions=sequence(rules.position);
export const dockPositionOffsets=sequence(rules.positionOffset);
export const dockBottomOffsets=sequence(rules.bottomOffset);
export const dockIconSpacings=sequence(rules.iconSpacing);
const busy=state=>model.busy.includes(state.dockStatus);

function rangeProps(key,dock,disabled){
  const {id,unit,requires}=sliders[key];
  const inactive=disabled||!!requires&&!(dock[requires]??defaults[requires]);
  return {id,unit,inactive,value:Number(dock[key]??defaults[key]),limits:rules[key]};
}
function rangeControl(key,label,dock,disabled){
  const {id,unit,inactive,value,limits}=rangeProps(key,dock,disabled);
  return settingsRange(id,label,value,...limits,unit,inactive,'dock',key);
}
const animationLabels={
  animation:['启用神灯动画','Enable Genie animation'],animateRestore:['还原与最大化动画','Restore and maximize'],
  animateLaunch:['应用打开动画','App opening'],animateClose:['窗口关闭动画','Window closing']
};
const animationOptions=()=>model.animation.map(key=>[key,t(...animationLabels[key]),defaults[key]]);
function animationGroup(dock,disabled){
  const row=([key,label,fallback])=>`<div class="setting-row"><label>${label}</label>${toggle(dock[key]??fallback,label,'dock-'+key,disabled||key!=='animation'&&!dock.animation)}</div>`;
  const [master,...options]=animationOptions();
  return settingsGroup(row(master)+`<div data-dock-animation-options${dock.animation?'':' hidden'}><div class="setting-row">${rangeControl('animationDuration',t('动画时长','Duration'),dock,disabled)}</div>${options.map(row).join('')}</div>`,t('动画','Animation'));
}

export function validDockSummonShortcut(code) {
  return Number.isInteger(code)&&code>=0&&code<model.shortcuts.length*8&&
    !!(model.shortcuts[code>>>3]&(1<<(code&7)));
}

function accepts(rule,value,screenCount) {
  switch(rule){
    case 'boolean':return typeof value==='boolean';
    case 'shortcut':return validDockSummonShortcut(value);
    case 'screens':return validScreenNames(value,screenCount);
    default:return typeof rule[0]==='number'
      ?Number.isInteger(value)&&value>=rule[0]&&value<=rule[1]
      :rule.includes(value);
  }
}
export const validDockCommand=(key,value)=>typeof key==='string'&&Object.hasOwn(commands,key)&&accepts(commands[key],value);
export function validDockState(m) {
  if(!m||typeof m!=='object'||Array.isArray(m)||!required.every(key=>Object.hasOwn(m,key)))return false;
  if(Object.keys(m).some(key=>!Object.hasOwn(rules,key)))return false;
  for(const key of fields){
    if(!Object.hasOwn(m,key))continue;
    if(m[key]===undefined&&allowUndefined.includes(key))continue;
    if(!accepts(rules[key],m[key],m.screenCount))return false;
  }
  return !m.saved||Object.entries(protocol.savedRequires).every(([key,value])=>m[key]===value);
}

const preferenceKeys=Object.keys(defaults);
export function dockSnapshot(state,m){
  const dock={...defaults};
  for(const key of preferenceKeys)dock[key]=m[key]??defaults[key];
  if(m.screenNames)dock.screenNames=m.screenNames;
  const waiting=state.dockStatus==='saving'&&m.result==='snapshot';
  const failed=!!m.error||m.loadStatus==='failed';
  const flags=Number(waiting)|(Number(failed)<<1)|(Number(!!m.saved)<<2)|(Number(m.loadStatus==='recovered')<<3);
  return {...state,dock,dockError:m.error,dockLoadStatus:m.loadStatus,dockMaterialStatus:m.materialStatus,
    dockStatus:model.status[flags]};
}

export function dockSummonShortcutFromEvent(event) {
  const code=shortcutFromEvent(event);
  return code!==null&&validDockSummonShortcut(code)?code:null;
}

const summonLabel=code=>shortcutLabel(code)||t('点击设置快捷键','Click to set shortcut');
const usesSummonShortcut=dock=>dock.summonEnabled;
const summonConflict=state=>state.dock.enabled&&usesSummonShortcut(state.dock)&&state.dock.summonShortcutCode&&
  !busy(state)&&state.dock.summonHotkeyRegistered===false?t('快捷键不可用，请换一组','Shortcut unavailable. Choose another.') : '';
function summonShortcutRow(state){
  const {summonShortcutCode:code}=state.dock, visible=usesSummonShortcut(state.dock), disabled=busy(state)||!visible;
  const clear=t('清除快捷键','Clear shortcut'),error=summonConflict(state);
  return `<div class="setting-row dock-summon-shortcut-row"${visible?'':' hidden'}><label for="dock-summon-key">${t('唤出快捷键','Summon shortcut')}</label>`+
    `<div class="dock-shortcut-field"><button id="dock-summon-key" class="dock-shortcut-record" type="button" data-dock-summon-shortcut aria-pressed="false" aria-describedby="dock-key-error" ${code?'':'data-empty'} ${disabled?'disabled':''}>${h(summonLabel(code))}</button>`+
    `<button type="button" class="dock-shortcut-clear" data-action="dock-summon-clear" title="${h(clear)}" aria-label="${h(clear)}" ${code?'':'hidden'} ${disabled?'disabled':''}><span aria-hidden="true">×</span></button></div>`+
    `<span id="dock-key-error" class="dock-shortcut-error" data-dock-summon-status role="status" ${error?'':'hidden'}>${h(error)}</span></div>`;
}
export function mountDockSummonShortcut(root,{getState,onShortcut,onCaptureChange}) {
  let active=null,candidate=null;
  const feedback=text=>{
    const status=root.querySelector('[data-dock-summon-status]');
    if(status){status.textContent=text;status.hidden=!text;}
  };
  const cancel=()=>{
    const wasActive=active!==null;
    if(active){active.setAttribute('aria-pressed','false');active.textContent=summonLabel(getState().dock.summonShortcutCode);}
    active=null;candidate=null;feedback(summonConflict(getState()));
    if(wasActive)onCaptureChange?.(false);
  };
  const start=()=>{
    cancel();
    const state=getState();
    const recorder=root.querySelector('[data-dock-summon-shortcut]');
    if(!recorder||busy(state)||!usesSummonShortcut(state.dock))return false;
    recorder.focus();
    if(root.ownerDocument.activeElement!==recorder)return false;
    active=recorder;recorder.setAttribute('aria-pressed','true');
    recorder.textContent=t('按下组合键','Press shortcut');feedback('');
    onCaptureChange?.(true);return true;
  };
  const click=event=>{if(event.target.closest('[data-dock-summon-shortcut]'))start();};
  const keydown=event=>{
    if(!active||event.target!==active||root.ownerDocument.activeElement!==active)return;
    if(busy(getState())){cancel();return;}
    event.preventDefault();event.stopPropagation();
    if(event.key==='Escape'){cancel();return;}
    if(event.repeat||['Alt','Control','Shift','Meta'].includes(event.key))return;
    const code=dockSummonShortcutFromEvent(event);
    candidate=code===null?null:{key:event.code,code};
    feedback(code===null?t('此组合键不可用','This key combination is unavailable'): '');
    active.textContent=code===null?t('按下组合键','Press shortcut'):shortcutLabel(code);
  };
  const keyup=event=>{
    if(!active||event.target!==active||root.ownerDocument.activeElement!==active)return;
    event.preventDefault();event.stopPropagation();
    if(!candidate||candidate.key!==event.code||busy(getState()))return;
    const code=candidate.code;cancel();onShortcut(code);
  };
  const blur=event=>{if(event.target===active)cancel();};
  const composition=event=>{if(event.target===active)cancel();};
  root.addEventListener('click',click);root.addEventListener('keydown',keydown);
  root.addEventListener('keyup',keyup);root.addEventListener('blur',blur,true);
  root.addEventListener('compositionstart',composition);
  root.ownerDocument.defaultView.addEventListener('blur',cancel);
  return {start,cancel,sync(){
    const state=getState(),recorder=root.querySelector('[data-dock-summon-shortcut]');
    const disabled=busy(state)||!usesSummonShortcut(state.dock);
    if(active&&(disabled||active!==recorder))cancel();
    if(recorder&&recorder!==active){
      recorder.textContent=summonLabel(state.dock.summonShortcutCode);
      recorder.toggleAttribute('data-empty',!state.dock.summonShortcutCode);
      syncSettingsControlBusy(recorder,disabled);
    }
    const clear=root.querySelector('[data-action="dock-summon-clear"]');
    if(clear){clear.hidden=!state.dock.summonShortcutCode;clear.disabled=disabled;}
    if(!active)feedback(summonConflict(state));
  },dispose(){cancel();root.removeEventListener('click',click);
    root.removeEventListener('keydown',keydown);root.removeEventListener('keyup',keyup);
    root.removeEventListener('blur',blur,true);root.removeEventListener('compositionstart',composition);
    root.ownerDocument.defaultView.removeEventListener('blur',cancel);}};
}

export function dockStatus(state) {
  if(state.dockStatus==='loading')return t('正在读取设置...','Loading settings...');
  if(state.dockStatus==='saving')return '';
  if(state.dockStatus==='unavailable')return t('桌面宿主未连接，Dock 设置未保存','Desktop host disconnected. Dock settings were not saved.');
  if(state.dockStatus==='error')return {
    screen:t('所选屏幕未连接，请重新选择','The selected screen is disconnected. Choose another screen.'),
    runtime:t('Dock 启动失败，请检查安装文件','Could not start the Dock. Check the installation files.'),
    save:t('Dock 设置保存失败，请重试','Could not save Dock settings. Please try again.'),
    rollback:t('Dock 恢复失败，请重新启用','Could not restore the Dock. Enable it again.'),
    launchpad:t('启动台打开失败，请确认屏幕空间足够','Could not open the launchpad. Make sure the screen has enough space.'),
    'collection-popup':t('收纳组打开失败，请重试','Could not open the group. Please try again.'),
    limit:t('数量已达上限：Dock 最多固定 32 项，启动台最多添加 200 项','Limit reached: up to 32 Dock items and 200 added launchpad items.'),
  }[state.dockError]||t('Dock 配置读取失败，当前使用默认设置；尚未保存','Could not load Dock settings. Using defaults; not yet saved.');
  if(state.dockLoadStatus==='recovered')return t('已从备份恢复 Dock 配置，尚未保存到主配置','Dock settings restored from backup; not yet saved to the main configuration.');
  if(state.dockMaterialStatus==='transparent-fallback')return t('当前使用兼容材质','Using a compatible material.');
  if(state.dockMaterialStatus==='native-starting')return t('正在准备 Dock 材质...','Preparing the Dock material...');
  return '';
}

export function dockNotice(state,{previousStatus,hasInlineStatus=false}={}) {
  if(hasInlineStatus)return null;
  if(model.notices.includes(state.dockStatus))return dockStatus(state);
  if(state.dockStatus==='saved'&&previousStatus==='saving')return t('Dock 设置已应用并保存','Dock settings applied and saved');
  return null;
}

function screenButtons(dock,disabled) {
  const ids=Array.from({length:dock.screenCount??1},(_,index)=>index+1);
  return settingsScreenButtons('dock',ids,dock,disabled);
}
const disconnected=dock=>(dock.screen??1)>(dock.screenCount??1);
const dockEdges=()=>[['top',t('顶部','Top')],['bottom',t('底部','Bottom')],['left',t('左侧','Left')],['right',t('右侧','Right')]];
const verticalDock=edge=>model.layout[edge]?.axis==='vertical';
const positionLabels=edge=>verticalDock(edge)?[t('垂直位置','Vertical position'),t('上偏移','Upward offset'),t('下偏移','Downward offset')]:
  [t('水平位置','Horizontal position'),t('左偏移','Left offset'),t('右偏移','Right offset')];
const edgeOffsetLabel=edge=>model.layout[edge]?.offset==='bottom'?t('距底部上移','Raise from bottom'):t('距屏幕边缘','Distance from edge');

export function dockSummary(dock) {
  const edge=dock.edge??defaults.edge;
  const material=materials().find(([key])=>key===dock.material)?.[1];
  const side=dockEdges().find(([key])=>key===edge)?.[1];
  const [,start,end]=positionLabels(edge);
  const alignment=dock.positionMode==='left'?start:dock.positionMode==='right'?end:t('居中','center');
  return material+'  ·  '+side+t('',' ')+alignment;
}

const centerBusy=state=>['loading','saving'].includes(state.controlCenterStatus);
const centerMaterial=state=>state.controlCenter?.material??'follow';
function centerSummary(state) {
  if(state.controlCenterStatus==='loading')return t('正在读取外观…','Loading appearance…');
  const follow=centerMaterial(state)==='follow';
  const selected=follow?state.dock.material:centerMaterial(state);
  const label=materials().find(([value])=>value===selected)?.[1]??'';
  return follow?t(`跟随 Dock（${label}）`,`Following Dock (${label})`):t(`独立外观（${label}）`,`Custom (${label})`);
}
function centerSettings(state) {
  const material=centerMaterial(state), locked=centerBusy(state);
  const trayLabel=t('在 Dock 中显示控制中心','Show Control Center in the Dock');
  const title=t('独立材质','Custom material');
  const reset=t('恢复并跟随 Dock','Reset to Dock');
  const choices=materials().map(([value,label])=>
    `<button type="button" style="flex:0 0 auto" data-control-center-material="${value}" aria-pressed="${material===value}" ${locked?'disabled':''}>${label}</button>`).join('');
  return settingsGroup(
    `<div class="setting-row"><label>${trayLabel}</label>${toggle(state.dock.systemTray,trayLabel,'dock-system-tray',busy(state))}</div>`+
    `<div class="setting-row"><span class="setting-row__label" data-center-summary aria-live="polite">${h(centerSummary(state))}</span>`+
    `<button type="button" class="reset settings-reset-button" data-control-center-material="follow" ${locked||material==='follow'?'disabled':''}>${reset}</button></div>`+
    `<div class="setting-row dock-material-row"><span class="setting-row__label" id="center-material-label">${title}</span><div class="island-appearance__segments" role="group" aria-labelledby="center-material-label">${choices}</div></div>`+
    `<p class="glass-settings__note">${t('选择材质后，控制中心和设备电量等子页会使用同一套独立外观。恢复后将清除独立参数。','Choose a material for Control Center and all its pages, including device batteries. Reset clears custom settings.')}</p>`,
    t('外观','Appearance'))+
    `<div data-control-center-options${material==='follow'?' hidden':''}>${glassSettingsSection('controlCenter')}</div>`;
}
function syncCenterControls(root,state) {
  const options=root.querySelector('[data-control-center-options]');
  if(!options)return;
  const selected=centerMaterial(state);
  options.hidden=selected==='follow';
  const summary=root.querySelector('[data-center-summary]');
  if(summary)summary.textContent=centerSummary(state);
  root.querySelectorAll('[data-control-center-material]').forEach(button=>{
    const value=button.dataset.controlCenterMaterial;
    if(value!=='follow')button.setAttribute('aria-pressed',String(value===selected));
    syncSettingsControlBusy(button,centerBusy(state)||(value==='follow'&&selected==='follow'));
  });
}

export function dockPage(state,tab='dock') {
  if(tab==='launchpad')tab='settings';
  if(!['dock','settings','controlCenter','details'].includes(tab))tab='dock';
  const title=t('Dock栏美化','Dock');
  const description=t('启动台与常用应用','Launchpad and favourite apps');
  const disabled=busy(state);
  const reflectionLabel=t('图标倒影','Icon reflection');
  const materialLabel=t('材质设置','Material settings');
  const launchpadLabel=t('启用启动台','Enable launchpad');
  const launchpadEnabled=state.dock.launchpadEnabled??defaults.launchpadEnabled;
  const appearance=rows=>settingsGroup(rows,t('尺寸','Size'));
  const positionMode=state.dock.positionMode??defaults.positionMode;
  const edge=state.dock.edge??defaults.edge;
  const [positionLabel,firstOffset,lastOffset]=positionLabels(edge);
  const positionOptions=[['center',t('居中','Center')],['left',firstOffset],['right',lastOffset]];
  const body=tab==='dock'?
    appearance(`<div class="setting-row">${rangeControl('iconScale',t('图标大小','Icon size'),state.dock,disabled)}</div>`+
    `<div class="setting-row">${rangeControl('iconSpacing',t('图标间距','Icon spacing'),state.dock,disabled)}</div>`)+
    settingsGroup(`<div class="setting-row"><label for="dock-edge">${t('Dock栏位置','Dock position')}</label><select id="dock-edge" aria-label="${t('Dock栏位置','Dock position')}" ${disabled?'disabled':''}>${dockEdges().map(([value,label])=>`<option value="${value}" ${edge===value?'selected':''}>${label}</option>`).join('')}</select></div>`+
    `<div class="setting-row dock-position-row"><span class="setting-row__label" id="dock-position-label">${positionLabel}</span><div class="island-appearance__segments" id="dock-position-mode" role="group" aria-labelledby="dock-position-label">${positionOptions.map(([value,label])=>
      `<button type="button" data-dock-position="${value}" aria-pressed="${positionMode===value}" ${disabled?'disabled':''}>${label}</button>`).join('')}</div></div>`+
    `<div class="setting-row" data-dock-position-offset-row${positionMode==='center'?' hidden':''}>${rangeControl('positionOffset',t('偏移量','Offset'),state.dock,disabled)}</div>`+
    `<div class="setting-row">${rangeControl('bottomOffset',edgeOffsetLabel(edge),state.dock,disabled)}</div>`,t('位置','Position'))+
    settingsGroup(`<div class="setting-row"><label>${reflectionLabel}</label>${toggle(state.dock.reflection,reflectionLabel,'dock-reflection',disabled)}</div>`+
    `<div class="setting-row">${rangeControl('reflectionRatio',t('倒影比例','Reflection ratio'),state.dock,disabled)}</div>`+
    `<div class="setting-row">${rangeControl('reflectionTransparency',t('透明度比例','Transparency'),state.dock,disabled)}</div>`,reflectionLabel):
    tab==='settings'?
    settingsGroup(`<div class="setting-row"><span class="setting-row__label">${t('中键关闭窗口','Middle-click to close')}</span>${toggle(!!state.middleClose?.enabled,t('中键关闭窗口','Middle-click to close'),'middleClose-toggle',['loading','saving'].includes(state.middleCloseStatus))}</div>`,t('图标操作','Icon actions'))+
    settingsGroup(`<div class="setting-row dock-material-row"><span class="setting-row__label" id="dock-material-label">${materialLabel}</span><div class="island-appearance__segments" id="dock-material" role="group" aria-labelledby="dock-material-label">${materials().map(([value,label])=>
      `<button type="button" data-dock-material="${value}" aria-pressed="${state.dock.material===value}" ${disabled?'disabled':''}>${label}</button>`).join('')}</div></div>`,t('材质','Material'))+
    glassSettingsSection('dock')+
    animationGroup(state.dock,disabled)+
    settingsGroup(`<div class="setting-row"><label>${launchpadLabel}</label>${toggle(launchpadEnabled,launchpadLabel,'dock-launchpad-enabled',disabled)}</div>`+
    `<div class="setting-row">${rangeControl('launchpadScale',t('启动台大小','Launchpad size'),state.dock,disabled)}</div>`+
    `<div class="setting-row">${rangeControl('launchpadIconScale',t('启动台图标大小','Launchpad icon size'),state.dock,disabled)}</div>`,t('启动台','Launchpad'))+
    settingsGroup(`<div class="setting-row dock-display-row"><span id="dock-screen-label">${t('显示策略','Display policy')}</span><div class="island-appearance__segments" role="group" aria-labelledby="dock-screen-label" data-dock-screens="${state.dock.screenCount??1}">${screenButtons(state.dock,disabled)}</div></div>`+
    settingsScreenName(state.dock)+
    `<p data-dock-screen-unavailable ${disconnected(state.dock)?'':'hidden'}>${t('所选屏幕未连接，暂在主屏显示','The selected screen is disconnected. Showing on the primary screen for now.')}</p>`+
    `<div class="setting-row"><label>${t('开始菜单','Start menu')}</label>${toggle(state.dock.showStartMenu??defaults.showStartMenu,t('开始菜单','Start menu'),'dock-show-start-menu',disabled)}</div>`+
    `<div class="setting-row"><label>${t('运行区','Running apps')}</label>${toggle(state.dock.showRunning??defaults.showRunning,t('运行区','Running apps'),'dock-show-running',disabled)}</div>`+
    `<div class="setting-row dock-display-row" data-dock-running-style${state.dock.showRunning===false?' hidden':''}><span id="dock-running-style-label">${t('显示方式','Display style')}</span><div class="island-appearance__segments" role="group" aria-labelledby="dock-running-style-label">${[[false,t('图标','Icon')],[true,t('预览','Preview')]].map(([preview,label])=>
      `<button type="button" data-dock-running-preview="${preview}" aria-pressed="${preview===(state.dock.runningPreview??false)}" ${disabled?'disabled':''}>${label}</button>`).join('')}</div></div>`+
    (systemTrayAvailable?`<div class="setting-row"><label>${t('控制中心','Control center')}</label>${toggle(state.dock.systemTray,t('控制中心','Control center'),'dock-system-tray',disabled)}</div>`:'')+
    `<div class="setting-row"><label>${t('系统托盘','System tray')}</label>${toggle(state.dock.showNotificationArea??defaults.showNotificationArea,t('系统托盘','System tray'),'dock-show-notification-area',disabled)}</div>`,t('显示','Display'))+
    settingsGroup(`<div class="setting-row"><label>${t('启用唤出','Enable summon')}</label>${toggle(state.dock.summonEnabled,t('Dock 栏唤出','Summon Dock'),'dock-summon-enabled',disabled)}</div>`+
    summonShortcutRow(state),t('Dock 栏唤出','Summon Dock'))+
    settingsReset('dock-reset',disabled,{currentStyle:true}):
    tab==='controlCenter'?centerSettings(state):
    `<div class="settings-details"><h3>${t('功能说明','About the Dock')}</h3>`+
    `<p>${t('启动台显示桌面上的图标（桌面本身不变），可以搜索，也可以用“添加”加入文件和文件夹。将运行区图标拖过分隔线，松开即可固定到应用区的对应位置。也可以右键固定或移除图标。','The launchpad shows your desktop icons (the desktop itself is unchanged); search them or use Add for files and folders. Drag a running app across the divider and drop it where you want to pin it. You can also right-click to pin or unpin.')}</p></div>`;
  return settingsFrame({title,description,tab,body,status:dockStatus(state),error:state.dockStatus==='error',
    scope:'dock',backLabel:t('返回桌面美化','Back to desktop styles'),
    pageTitle:tab==='controlCenter'?t('控制中心','Control Center'):title,
    navigationPages:[['dock',t('Dock','Dock')],['settings',t('设置','Settings')],
      ['controlCenter',t('控制中心','Control Center'),'control-center'],['details',t('详情','Details')]]});
}

export function syncDockControls(root,state) {
  const disabled=busy(state);
  syncCenterControls(root,state);
  root.querySelectorAll('[data-action="dock-toggle"]').forEach(button=>{
    button.classList.toggle('checked',state.dock.enabled);
    button.setAttribute('aria-checked',String(state.dock.enabled));button.disabled=disabled;
    button.title=t('Dock栏美化','Dock');
  });
  root.querySelectorAll('[data-dock-material]').forEach(button=>{
    button.setAttribute('aria-pressed',String(button.dataset.dockMaterial===state.dock.material));
    syncSettingsControlBusy(button,disabled);
  });
  const style=root.querySelector('[data-dock-running-style]');
  if(style){
    style.hidden=state.dock.showRunning===false;
    style.querySelectorAll('[data-dock-running-preview]').forEach(button=>{
      button.setAttribute('aria-pressed',String((button.dataset.dockRunningPreview==='true')===(state.dock.runningPreview??false)));
      syncSettingsControlBusy(button,disabled||style.hidden);
    });
  }
  const screens=root.querySelector('[data-dock-screens]');
  if(screens){
    const count=String(state.dock.screenCount??1);
    if(screens.dataset.dockScreens!==count){screens.dataset.dockScreens=count;screens.innerHTML=screenButtons(state.dock,disabled);}
    syncSettingsScreens(root,'dock',state.dock,button=>syncSettingsControlBusy(button,disabled));
  }
  const hint=root.querySelector('[data-dock-screen-unavailable]');
  if(hint)hint.hidden=!disconnected(state.dock);
  const mode=state.dock.positionMode??defaults.positionMode;
  const edge=state.dock.edge??defaults.edge, edgeSelect=root.querySelector('#dock-edge');
  if(edgeSelect){edgeSelect.value=edge;edgeSelect.disabled=disabled;}
  const [positionLabel,firstOffset,lastOffset]=positionLabels(edge);
  const label=root.querySelector('#dock-position-label');
  if(label)label.textContent=positionLabel;
  const offsetLabel=root.querySelector('label[for="dock-bottom-offset"]');
  if(offsetLabel)offsetLabel.textContent=edgeOffsetLabel(edge);
  root.querySelectorAll('[data-dock-position]').forEach(button=>{
    if(button.dataset.dockPosition!=='center')button.textContent=button.dataset.dockPosition==='left'?firstOffset:lastOffset;
    button.setAttribute('aria-pressed',String(button.dataset.dockPosition===mode));
    syncSettingsControlBusy(button,disabled);
  });
  const offsetRow=root.querySelector('[data-dock-position-offset-row]');
  if(offsetRow)offsetRow.hidden=mode==='center';
  const animationControls=root.querySelector('[data-dock-animation-options]');
  if(animationControls)animationControls.hidden=!state.dock.animation;
  for(const [key,,fallback] of animationOptions()){
    const checked=state.dock[key]??fallback;
    root.querySelectorAll('[data-action="dock-'+key+'"]').forEach(button=>{
      button.classList.toggle('checked',checked);button.setAttribute('aria-checked',String(checked));
      syncSettingsControlBusy(button,disabled||key!=='animation'&&!state.dock.animation);
    });
  }
  for(const key of Object.keys(sliders)){
    const {id,unit,inactive,value,limits}=rangeProps(key,state.dock,disabled);
    syncSettingsRange(root,id,value,...limits,unit,inactive);
  }
  const launchpadEnabled=state.dock.launchpadEnabled??defaults.launchpadEnabled;
  root.querySelectorAll('[data-action="dock-launchpad-enabled"]').forEach(button=>{
    button.classList.toggle('checked',launchpadEnabled);
    button.setAttribute('aria-checked',String(launchpadEnabled));syncSettingsControlBusy(button,disabled);
  });
  root.querySelectorAll('[data-action="dock-reflection"]').forEach(button=>{
    button.classList.toggle('checked',state.dock.reflection);
    button.setAttribute('aria-checked',String(state.dock.reflection));syncSettingsControlBusy(button,disabled);
  });
  root.querySelectorAll('[data-action="dock-show-start-menu"]').forEach(button=>{
    const shown=state.dock.showStartMenu??defaults.showStartMenu;
    button.classList.toggle('checked',shown);
    button.setAttribute('aria-checked',String(shown));syncSettingsControlBusy(button,disabled);
  });
  root.querySelectorAll('[data-action="dock-show-running"]').forEach(button=>{
    const shown=state.dock.showRunning??defaults.showRunning;
    button.classList.toggle('checked',shown);
    button.setAttribute('aria-checked',String(shown));syncSettingsControlBusy(button,disabled);
  });
  root.querySelectorAll('[data-action="dock-system-tray"]').forEach(button=>{
    button.classList.toggle('checked',state.dock.systemTray);
    button.setAttribute('aria-checked',String(state.dock.systemTray));syncSettingsControlBusy(button,disabled);
  });
  root.querySelectorAll('[data-action="dock-show-notification-area"]').forEach(button=>{
    const shown=state.dock.showNotificationArea??defaults.showNotificationArea;
    button.classList.toggle('checked',shown);
    button.setAttribute('aria-checked',String(shown));syncSettingsControlBusy(button,disabled);
  });
  const reset=root.querySelector('[data-action="dock-reset"]');if(reset)syncSettingsControlBusy(reset,disabled);
  root.querySelectorAll('[data-action="dock-summon-enabled"]').forEach(button=>{
    button.classList.toggle('checked',state.dock.summonEnabled);
    button.setAttribute('aria-checked',String(state.dock.summonEnabled));syncSettingsControlBusy(button,disabled);
  });
  const shortcutRow=root.querySelector('.dock-summon-shortcut-row');
  if(shortcutRow)shortcutRow.hidden=!usesSummonShortcut(state.dock);
  const status=root.querySelector('[data-settings-scope="dock"] .status');
  if(status) {
    status.textContent=dockStatus(state);status.hidden=!status.textContent;
    status.setAttribute('role',state.dockStatus==='error'?'alert':'status');
    status.classList.toggle('error',state.dockStatus==='error');
  }
  root.querySelectorAll('[data-settings-scope="dock"] button').forEach(button=>{
    if(!button.title)button.title=button.getAttribute('aria-label')||button.textContent.trim();
  });
}
