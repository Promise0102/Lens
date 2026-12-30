import {toggle} from './dom.js';
import {t} from './localization.js';
import {glassSettingsSection} from './glass-settings.js';
import {settingsFrame,settingsGroup,settingsReset,syncSettingsControlBusy} from './settings-frame.js';

const materials=()=>[
  ['liquid-glass',t('液态玻璃','Liquid glass')],
  ['frosted-glass',t('磨砂玻璃','Frosted glass')],
  ['acrylic',t('亚克力材质','Acrylic')],
  ['none',t('无材质','No material')],
];
const busy=state=>['loading','saving','unavailable'].includes(state.mifiStatus);
const label=()=>t('WiFi 小窗','WiFi mini window');

function cardControls(state) {
  const card=t('显示桌面卡片','Show desktop card');
  const manage=t('显示 WiFi 管理按钮','Show WiFi management button');
  const hint=t('隐藏后，可右键点击桌面卡片打开管理窗口。','When hidden, right-click the desktop card to open the manager.');
  const open=t('打开管理窗口','Open manager');
  return settingsGroup(
    `<div class="setting-row"><span class="setting-row__label">${card}</span>${toggle(state.mifi.enabled,card,'mifi-toggle',busy(state))}</div>`+
    `<div class="setting-row"><span class="setting-row__label">${manage}<small id="mifi-management-hint" class="mifi-hint">${hint}</small></span>${toggle(state.mifi.showButton!==false,manage,'mifi-show-button',busy(state),false,'mifi-management-hint')}</div>`+
    `<div class="setting-row"><span class="setting-row__label">${t('路由器管理','Router management')}</span><button type="button" class="mifi-open" data-action="mifi-open">${open}<svg viewBox="0 0 16 16" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 4H3v9h9v-3M9 3h4v4M13 3l-6 6"/></svg></button></div>`,
    t('桌面卡片','Desktop card'));
}

function materialControls(state) {
  const options=materials().map(([value,name])=>
    `<button type="button" data-mifi-material="${value}" aria-pressed="${state.mifi.material===value}" ${busy(state)?'disabled':''}>${name}</button>`).join('');
  return settingsGroup(`<div class="setting-row dock-material-row"><span class="setting-row__label" id="mifi-material-label">${t('材质设置','Material settings')}</span><div class="island-appearance__segments" role="group" aria-labelledby="mifi-material-label">${options}</div></div>`,
    t('材质','Material'))+glassSettingsSection('mifi')+
    settingsReset('mifi-reset',busy(state),{title:t('恢复卡片默认材质、圆角及全部参数','Restore the default card material, corner radius and appearance')});
}

export function mifiPage(state,tab='settings') {
  if(tab!=='details')tab='settings';
  const details=`<div class="settings-details"><h3>${t('桌面卡片','Desktop card')}</h3>
    <p>${t('卡片显示网络类型、频段、温度和最近三条短信。首次使用时，打开管理窗口并登录路由器。','The card displays network type, band, temperature and the three latest texts. Open the manager to sign in to your router first.')}</p>
    <p>${t('右键点击卡片可打开管理窗口。隐藏管理按钮不会关闭卡片。','Right-click the card to open the manager. Hiding the management button keeps the card visible.')}</p>
    <p>${t('重置本组仅影响当前一组参数。页面右上角的恢复默认会重置全部外观设置。','Reset group changes only the selected group. Restore defaults at the top of the settings page resets the entire card appearance.')}</p></div>`;
  return settingsFrame({title:label(),scope:'mifi',tab,body:tab==='details'?details:cardControls(state)+materialControls(state),
    backLabel:t('返回桌面美化','Back to desktop styles')});
}

export function syncMifiControls(root,state) {
  const disabled=busy(state);
  for(const [action,on] of [['mifi-toggle',state.mifi.enabled],['mifi-show-button',state.mifi.showButton!==false]]) {
    root.querySelectorAll(`[data-action="${action}"]`).forEach(button=>{
      button.classList.toggle('checked',on);
      button.setAttribute('aria-checked',String(on));
      syncSettingsControlBusy(button,disabled);
    });
  }
  root.querySelectorAll('[data-mifi-material]').forEach(button=>{
    button.setAttribute('aria-pressed',String(button.dataset.mifiMaterial===state.mifi.material));
    syncSettingsControlBusy(button,disabled);
  });
  const reset=root.querySelector('[data-action="mifi-reset"]');
  if(reset)syncSettingsControlBusy(reset,disabled);
}
