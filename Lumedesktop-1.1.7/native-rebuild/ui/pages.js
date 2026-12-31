import { escapeHTML as h, back, toggle } from "./dom.js";
import { modules, widgets, localizedItem } from "./catalog.js";
import { t } from "./localization.js";
import { searchCatalog, taskbarDisplayedPreferences, organizerDisplayedEnabled } from "./state.js";
import { organizerStatus } from "./organizer.js";
import {homeModules,homeDescription,homeIcon,homePreview} from './desktop-home.js';

export function toolbar(query = "", searching = false, filter = 'all') {
  const title = searching ? t("搜索结果","Search results") : t("桌面美化","Desktop styles");
  const previous = searching ? back(t("返回桌面美化","Back to desktop styles")) : "";
  const filters=[['all',t('全部','All')],['on',t('已开启','Enabled')],['off',t('未开启','Disabled')]];
  return `<header class="ModuleToolbar desktop-toolbar">
    ${previous}
    <h1 class="DesktopTitle">${title}</h1>
    ${searching?'':`<div class="home-filter" role="group" aria-label="${t('按开启状态筛选','Filter by status')}">
      ${filters.map(([value,label])=>`<button type="button" data-home-filter="${value}" aria-pressed="${filter===value}">${label}</button>`).join('')}
    </div>`}
    <div class="toolbar-side right">${searchBox(query)}</div>
  </header>`;
}
export function searchBox(query = "") {
  const label=t("搜索桌面模块和组件","Search modules and widgets");
  return `<form class="ModuleSearch" role="search"><svg width="15" height="15" viewBox="0 0 24 24" aria-hidden="true"><circle cx="10.5" cy="10.5" r="7" fill="none" stroke="currentColor" stroke-width="2.8"/><path d="m16 16 5 5" stroke="currentColor" stroke-width="2.8"/></svg><input class="SearchInput" name="q" autocomplete="off" spellcheck="false" placeholder="${label}" aria-label="${label}" value="${h(query)}"><button type="button" class="SearchClear" data-action="clear" aria-label="${t("清除搜索","Clear search")}" ${query ? "" : "hidden"}>×</button></form>`;
}
function petCardState({bongoCat:{enabled,running,error},bongoCatStatus:status}) {
  const pending=['loading','saving','unavailable'].includes(status)||(!enabled&&error==='missing');
  let description;
  if(status==='loading')description=t('正在读取桌宠状态…','Checking desktop pet…');
  else if(status==='saving')description=enabled?t('正在关闭桌宠…','Stopping desktop pet…'):t('正在启动桌宠…','Starting desktop pet…');
  else if(status==='unavailable')description=t('桌宠服务未响应，请重新打开 Lens','Desktop pet is unavailable. Reopen Lens.');
  else if(error==='missing')description=t('未找到 BongoCat 程序，请检查安装文件','BongoCat is missing. Check the installation.');
  else if(error==='save')description=t('桌宠设置未保存，请重试','Could not save the setting. Try again.');
  else if(error==='runtime')description=t('桌宠运行异常，请重试','Desktop pet error. Try again.');
  else if(enabled&&!running)description=t('桌宠未运行，请关闭后重新开启','Desktop pet stopped. Turn it off and on again.');
  else description=localizedItem(modules.find(item=>item.id==='bongoCat')).description;
  return {enabled,pending,description};
}
export function syncPetCard(root,state) {
  const pet=petCardState(state);
  syncMusicDesktopControls(root,pet,'bongoCat-toggle');
  const description=root.querySelector('#bongoCat-status');
  if(description)description.textContent=pet.description;
}
export function card(item, state, isWidget = false, home = false) {
  const display=localizedItem(item);
  const icon=home?homeIcon(item.id):'';
  if(item.id==='bongoCat') {
    const pet=petCardState(state);
    return `<article class="Card" data-module="bongoCat" aria-label="${h(display.title)}"><label>
      <span class="OpenButton">${icon}<span class="Title">${h(display.title)}</span><span class="Description" id="bongoCat-status" role="status">${h(pet.description)}</span></span>
      <span class="Toggle">${toggle(pet.enabled,display.title,'bongoCat-toggle',pet.pending,false,'bongoCat-status')}</span>
    </label></article>`;
  }
  const supported = ["clock","calendar","performance","pomodoro","countdown","moments","spectrum","almanac","todayTodo","weather","organizer","icons","taskbar","minimize","radial","dock","dynamicIsland","music","notes","middleClose","mifi","systemGlass","link","clipboard"].includes(item.id);
  const preferences = item.id==='music'?state.musicDesktop:item.id==='notes'?state.notes:item.id==='taskbar'?taskbarDisplayedPreferences(state):state[item.id];
  const enabled = item.id==='organizer'?organizerDisplayedEnabled(state):supported && !!preferences?.enabled;
  const status = item.id === "clock" ? state.status : state[`${item.id}Status`];
  const pending = item.id==='music'||item.id==='notes'?!!preferences?.pending:
    status === "saving" || (["taskbar","minimize","radial","dock","dynamicIsland","middleClose","mifi","systemGlass","link","clipboard"].includes(item.id) && status === "loading") ||
    (["systemGlass","link","clipboard"].includes(item.id) && status==="unavailable");
  const action = item.id === "clock" ? "toggle" : item.id==="clipboard"?"paste-toggle":supported ? `${item.id}-toggle` : "unsupported";
  const busyLabel=item.id==='organizer'?`<span class="organizer-pending" data-organizer-pending role="status" ${pending?'':'hidden'}>${pending?h(organizerStatus(state)):''}</span>`:'';
  const control=toggle(enabled, display.title, action, supported ? pending : true);
  const organizerControl=item.id==='organizer'?control.replace('<button ',`<button aria-busy="${pending}" title="${pending?h(organizerStatus(state)):''}" `):control;
  const title=home&&item.id==='dock'?t('Dock 美化','Dock'):display.title;
  const description=home?homeDescription(item.id,state,display.description):display.description;
  const material=home&&item.id==='dock'?` data-material="${h(preferences.material)}"`:'';
  return `<article class="Card" data-module="${item.id}"${material} aria-label="${h(display.title)}${isWidget ? t("组件"," widget") : t("模块"," module")}${t("卡片"," card")}">
    <button class="OpenButton" data-open="${item.id}" aria-label="${h(t(`打开${display.title}设置`,`Open ${display.title} settings`))}">
      ${icon}<h3 class="Title">${h(title)}</h3><p class="Description">${h(description)}</p>
      ${home?homePreview(item.id,state):''}
    </button>
    ${isWidget || item.toggle ? `<div class="Toggle">${busyLabel}${organizerControl}</div>` : ""}
  </article>`;
}
export function catalog(state, isWidgets, filter='all') {
  const items=isWidgets?widgets.filter(item=>!item.hidden):homeModules(modules);
  return `<div class="ExperienceRoot ${isWidgets?'widget-catalog':'home-surface'}">
    ${isWidgets?'':toolbar('',false,filter)}
    <div class="MarketShell"><section class="DesktopBeautyLayout">
      ${isWidgets?`<div class="list-back">${back(t("返回桌面美化","Back to desktop styles"))}</div>`:''}
      <div class="CardGrid" role="region" aria-label="${isWidgets?t('组件列表','Widgets'):t('桌面美化模块','Desktop styles')}">
        ${items.map(item=>card(item,state,isWidgets,!isWidgets)).join('')}
        ${isWidgets?'':`<p class="DesktopSearchEmpty" role="status">${t('没有符合条件的模块','No modules match this filter')}</p>`}
      </div>
    </section></div>
  </div>`;
}
export function syncMusicDesktopControls(root,state,action='music-toggle') {
  root.querySelectorAll(`[data-action="${action}"]`).forEach(button=>{
    button.classList.toggle('checked',state.enabled);
    button.setAttribute('aria-checked',String(state.enabled));
    button.disabled=state.pending;
  });
}
export function search(state) {
  const items = [...modules,...widgets].filter(item => !item.hidden);
  const result = searchCatalog(items,state.query);
  const cards = result.map(item => card(item,state,widgets.includes(item))).join("");
  const empty = `<p class="DesktopSearchEmpty" role="status">${t("没有找到匹配的桌面模块或组件","No matching modules or widgets found")}</p>`;
  return `<div class="ExperienceRoot home-results">${toolbar(state.query,true)}
    <div class="MarketShell"><section class="DesktopBeautyLayout">
      <div class="CardGrid" role="region" aria-label="${t("搜索结果","Search results")}">${cards || empty}</div>
    </section></div>
  </div>`;
}
export function unavailablePage(title) {
  return `<div class="settings"><div class="settings-head">${back()}<div><h3>${h(title)}</h3><p>${t("该功能暂未接入","This feature is not yet available")}</p></div></div><div class="settings-body"><p>${t(`此版本尚未接入${h(title)}，没有更改系统设置。`,`${h(title)} is not available in this version. System settings have not been changed.`)}</p></div></div>`;
}
