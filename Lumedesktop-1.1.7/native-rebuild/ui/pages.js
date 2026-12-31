import { escapeHTML as h, back, toggle } from "./dom.js";
import { modules, widgets, localizedItem } from "./catalog.js";
import { t } from "./localization.js";
import { searchCatalog, taskbarDisplayedPreferences, organizerDisplayedEnabled } from "./state.js";
import { organizerStatus } from "./organizer.js";
export function toolbar(query = "", searching = false) {
  const title = searching ? t("搜索结果","Search results") : t("桌面美化","Desktop styles");
  const previous = searching ? back(t("返回桌面美化","Back to desktop styles")) : "";
  return `<header class="ModuleToolbar desktop-toolbar">
    <div class="toolbar-side left">${previous}</div>
    <h1 class="DesktopTitle">${title}</h1>
    <div class="toolbar-side right">${searchBox(query)}</div>
  </header>`;
}
export function searchBox(query = "") {
  const label=t("搜索桌面模块和组件","Search modules and widgets");
  return `<form class="ModuleSearch" role="search"><svg width="15" height="15" viewBox="0 0 24 24" aria-hidden="true"><circle cx="10.5" cy="10.5" r="7" fill="none" stroke="currentColor" stroke-width="2.8"/><path d="m16 16 5 5" stroke="currentColor" stroke-width="2.8"/></svg><input class="SearchInput" name="q" autocomplete="off" spellcheck="false" placeholder="${label}" aria-label="${label}" value="${h(query)}"><button type="button" class="SearchClear" data-action="clear" aria-label="${t("清除搜索","Clear search")}" ${query ? "" : "hidden"}>×</button></form>`;
}
export function card(item, state, isWidget = false) {
  const display=localizedItem(item);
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
  return `<article class="Card" aria-label="${h(display.title)}${isWidget ? t("组件"," widget") : t("模块"," module")}${t("卡片"," card")}"><button class="OpenButton" data-open="${item.id}" aria-label="${h(t(`打开${display.title}设置`,`Open ${display.title} settings`))}"><h3 class="Title">${h(display.title)}</h3><p class="Description">${h(display.description)}</p></button>${isWidget || item.toggle ? `<div class="Toggle">${busyLabel}${organizerControl}</div>` : ""}</article>`;
}
export function catalog(state, isWidgets) {
  return `<div class="ExperienceRoot${isWidgets ? " widget-catalog" : ""}">${isWidgets ? "" : toolbar()}<div class="MarketShell"><section class="DesktopBeautyLayout">${isWidgets ? `<div class="list-back">${back(t("返回桌面美化","Back to desktop styles"))}</div>` : ""}<div class="CardGrid" role="region" aria-label="${isWidgets ? t("组件列表","Widgets") : t("桌面美化模块","Desktop styles")}">${(isWidgets ? widgets : modules).filter(item=>!item.hidden).map((item) => card(item, state, isWidgets)).join("")}</div></section></div></div>`;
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
  return `<div class="ExperienceRoot">${toolbar(state.query,true)}
    <div class="MarketShell"><section class="DesktopBeautyLayout">
      <div class="CardGrid" role="region" aria-label="${t("搜索结果","Search results")}">${cards || empty}</div>
    </section></div>
  </div>`;
}
export function unavailablePage(title) {
  return `<div class="settings"><div class="settings-head">${back()}<div><h3>${h(title)}</h3><p>${t("该功能暂未接入","This feature is not yet available")}</p></div></div><div class="settings-body"><p>${t(`此版本尚未接入${h(title)}，没有更改系统设置。`,`${h(title)} is not available in this version. System settings have not been changed.`)}</p></div></div>`;
}
