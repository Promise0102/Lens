import { createBridge, managerNavigation } from "./bridge.js";
import { prepareInitialView } from "./startup.js";
import {mountSettingsSelect} from './settings-frame.js';
import {mountSettingsChoice} from './settings-choice.js';
import {mountSettingsRanges} from './settings-range.js';
import {mountInteractionMotion} from './interaction-motion.js';
import {
  initialState,
  reduce,
  createClockPreviewTimer,
  createVisibilityCleanup,
} from "./state.js";
import { mountTitlebar } from "./titlebar.js";
import { catalog, syncMusicDesktopControls, syncPetCard, search, unavailablePage } from "./pages.js";
import {syncHomePreview} from './desktop-home.js';
import {updateClockPreview} from './clock.js';
import {mountRadialShortcut} from './radial.js';
import {mountDockSummonShortcut,syncDockControls} from './dock.js';
import {islandStatus,syncIslandControls,validIslandHoverDelay,previewIslandHoverDelay} from './dynamic-island.js';
import {createComponentSettingsController} from './component-settings.js';
import {createComponentSettingsCommands} from './component-settings-commands.js';
import {mountOrganizerTitleEditor} from './organizer.js';
import {updateIslandTime,timeSelection,timeShowsClock,timeControls} from './island-time.js';
import {islandStyleWidgets} from './island-styles.js';
import {mountExpandedWidgetPicker} from './expanded-widgets.js';
import {mountTodoBoards} from './todo-board.js';
import {mountIslandNotifications,syncIslandNotifications} from './island-notifications.js';
import {mountIslandTools} from './island-tools.js';
import {mountGlassSettings} from './glass-settings.js';
import { modules, widgets, localizedItem } from "./catalog.js";
import { isWindowDragTarget } from "./window-interaction.js";
import {createMusicDesktop,musicDesktopPage,syncMusicDesktopSettings} from './music-desktop.js';
import { mountApplicationSettings } from "./application-settings.js";
import { createNoticeController } from "./notice.js";
import { setLanguage, t } from "./localization.js";
import { DIAGNOSTICS_ENABLED, createDiagnosticsRecorder, buildDiagnosticReport, diagnosticReportText } from "./diagnostics.js";
const bridge = createBridge();
const manager = managerNavigation(window,bridge);
const diagnosticsRecorder = createDiagnosticsRecorder({enabled:DIAGNOSTICS_ENABLED});
const announcedDiagnosticMismatches=new Set();
const announcedDiagnosticFaults=new Set();
const diagnostics = {
  ...diagnosticsRecorder,
  clear() {
    announcedDiagnosticMismatches.clear();
    announcedDiagnosticFaults.clear();
    diagnosticsRecorder.clear();
  },
  buildReport: options => buildDiagnosticReport({
    ...options,
    version: "1.1.7",
    events: diagnosticsRecorder.list(),
    health: diagnosticsRecorder.health(),
    native: diagnosticsRecorder.native(),
    mismatches: diagnosticsRecorder.mismatches(),
  }),
  text: diagnosticReportText,
};
let state = initialState(),
  homeFilter = 'all',
  musicDesktopState = {enabled:false,pending:false},
  unavailableTitle = "",
  tab = "settings",
  applicationSettingsSection = "general",
  initialized = false;
const content = document.querySelector("#content"),
  app = document.querySelector("#app"),
  notice = document.querySelector("#notice");
const interactionMotion=mountInteractionMotion(app);
const notices = createNoticeController(notice);
// Unlike search, editors and settings, these two catalogs can be reconstructed
// without persisting any user input. A list opened via search retains history.
function allowIdleCatalog(generation) {
  const widgets=state.view==='widgets';
  const cleanPath=widgets ? state.history.length===1&&state.history[0]==='desktopBeauty'
                          : state.view==='desktopBeauty'&&!state.history.length;
  if(!cleanPath || homeFilter!=='all' || state.query || Object.values(state).includes('saving') ||
     musicDesktopState.pending || state.notes?.pending ||
     app.querySelector('.settings, dialog[open], [aria-modal="true"], [contenteditable="true"], [aria-busy="true"], textarea'))return;
  const grid=content.querySelector(widgets?'.widget-catalog .CardGrid':'.ExperienceRoot:not(.widget-catalog) .CardGrid');
  if(!grid || (!widgets&&content.querySelector('.desktop-toolbar input')?.value!==''))return;
  if([...content.querySelectorAll('input')].some(field=>field.value!==''))return;
  const scroll=Math.max(0,Math.round(grid.scrollTop));
  if(!Number.isSafeInteger(scroll)||scroll>999999)return;
  try {
    globalThis.chrome?.webview?.postMessage({version:1,scope:'lifecycle',
      action:widgets?'idleWidgets':'idleHome',generation,scroll});
  } catch { /* Failed handoff keeps the original page suspended in memory. */ }
}
const visibilityCleanup=createVisibilityCleanup(
  generation => { radialShortcut.cancel(); dockSummonShortcut.cancel(); allowIdleCatalog(generation); },
  generation=>bridge.lifecycle("cleanup",generation),
);
const chosenMaterial=component=>component==='music'?musicDesktopState.material||'liquid-glass':state[component]?.material;
const glass=mountGlassSettings(content,{send:(action,fields)=>bridge.glassSettings(action,fields),
  isLiquid:component=>chosenMaterial(component)==='liquid-glass',
  isFrosted:component=>chosenMaterial(component)==='frosted-glass',
  isAcrylic:component=>chosenMaterial(component)==='acrylic'});
const componentCommands=createComponentSettingsCommands({getState:()=>state,request,
  send:(...command)=>bridge.send(...command),showNotice,resetGlass:component=>glass.reset(component)});
const musicDesktopController=createMusicDesktop({
  send:(action,fields)=>bridge.musicDesktop(action,fields),
  onChange:value=>{
    musicDesktopState=value;
    syncMusicDesktopControls(content,value);
    syncMusicDesktopSettings(content,value);
    glass.sync();
  },
  onError:()=>showNotice(t('桌面音乐组件操作失败，请重试','Could not update the desktop music widget.')),
});
let organizerTimer=null;
const unmountOrganizerTitleEditor=mountOrganizerTitleEditor(content,{getState:()=>state,
  save:(collectionId,title)=>request('organizer','rename',collectionId,title),
  windowCommand:(action,fields)=>{
    if(state.organizerStatus==='saving'||state.organizerStatus==='loading')return;
    if(bridge.localFeature('organizerWindows',action,fields)){
      dispatch({type:'request',scope:'organizer',key:action});
      clearTimeout(organizerTimer);
      organizerTimer=setTimeout(()=>{if(state.organizerStatus==='saving')dispatch({type:'unavailable',scope:'organizer'});},12000);
    }else dispatch({type:'unavailable',scope:'organizer'});
  }});
const unmountSelect=mountSettingsSelect(content,(id,value)=>id==='music-desktop-material'
  ? musicDesktopController.setMaterial(value) : componentCommands.select(id,value));
const unmountChoice=mountSettingsChoice(content);
const radialShortcut=mountRadialShortcut(content,{
  getState:()=>state,onShortcut:code=>request('radial','shortcut',code),
  onCaptureChange:active=>bridge.send('radial','capture',active),
});
const dockSummonShortcut=mountDockSummonShortcut(content,{
  getState:()=>state,onShortcut:code=>request('dock','summonShortcut',code),
  onCaptureChange:active=>bridge.send('dock','summonCapture',active),
});
const componentSettings=createComponentSettingsController({
  root:content,showNotice,
  afterSync:scope=>{
    if(scope==='radial'||scope==='all')radialShortcut.sync();
    if(scope==='dock'||scope==='all')dockSummonShortcut.sync();
    unmountChoice.refresh();
  },
});
// A per-style key such as "pulse.barWidth" becomes v1|spectrum|pulse|barWidth|N.
const unmountRanges=mountSettingsRanges(content,(scope,key,value)=>{
  if(scope==='lyricOverlay')lyricPage?.set(key,value);
  else if(scope==='clipboard')clipboardPage?.setAppearance(key,value);
  else request(scope,...key.split('.'),value);
});
// Defer this optional settings panel until selected. Its native overlay runs
// separately, including while the island or the manager window is hidden.
let lyricPage=null;
// The home card stores only the process switch, never addresses or peer data.
let linkPage=null,clipboardPage=null,linkTimeout=null,stoppingLink=false;
async function openClipboard(panel){
  try{
    const {mountClipboard}=await import('./clipboard.js');
    if(!panel.isConnected)return;
    clipboardPage=mountClipboard(panel,requestLink,unmountChoice.refresh);
    requestLink('snapshot');
  }catch{
    if(panel.isConnected){
      panel.innerHTML=unavailablePage(t('剪贴板','Clipboard'));
      showNotice(t('剪贴板页面加载失败，请重新打开。','Reopen Clipboard to try again.'));
    }
  }
}
function syncLinkCard(){
  syncMusicDesktopControls(content,{enabled:state.clipboard.enabled,
    pending:['saving','loading','unavailable'].includes(state.clipboardStatus)},'paste-toggle');
  syncMusicDesktopControls(content,{enabled:state.link.enabled,
    pending:['saving','loading','unavailable'].includes(state.linkStatus)},'link-toggle');
}
function requestLink(action,fields={}){
  if(linkTimeout!==null)return;
  const fail=()=>{
    clearTimeout(linkTimeout);linkTimeout=null;
    state={...state,linkStatus:'unavailable',clipboardStatus:'unavailable'};
    syncLinkCard();linkPage?.offline();clipboardPage?.offline();
    if(!clipboardPage&&!linkPage&&action==='pasteHistory')showNotice(t('剪贴板未响应，请打开设置重试。','Open Clipboard to try again.'));
    else if(!linkPage&&!clipboardPage)showNotice(t('互联服务未响应，请打开互联重试。','Open Link to reconnect to the desktop service.'));
  };
  const status=action==='snapshot'?'loading':'saving';
  state={...state,linkStatus:status,clipboardStatus:status};
  syncLinkCard();linkPage?.busy(action);clipboardPage?.busy(action);
  // A native folder picker can remain open while the user compares locations.
  const wait=action==='chooseReceiveFolder'?300000:action==='restartLink'?35000:12000;
  linkTimeout=setTimeout(fail,wait);
  if(!bridge.localFeature('link',action,fields))fail();
}
async function toggleLink(){
  if(stoppingLink||linkTimeout!==null)return;
  if(!state.link.enabled){requestLink('enable');return;}
  stoppingLink=true;
  try{
    const {confirmStop}=await import('./link.js');
    if(state.link.enabled&&await confirmStop(app)&&state.link.enabled)requestLink('disable');
  }catch{
    showNotice(t('未能打开确认窗口，互联仍在运行。','Link is still on. Could not open the confirmation.'));
  }finally{stoppingLink=false;}
}
async function openLink(panel){
  try{
    const {mountLink}=await import('./link.js');
    if(!panel.isConnected)return;
    linkPage=mountLink(panel,requestLink,unmountChoice.refresh);
    requestLink('snapshot');
  }catch{
    if(panel.isConnected){
      panel.innerHTML=unavailablePage(t('互联','Link'));
      showNotice(t('互联页面未能加载，请重新打开。','Could not load Link. Please reopen it.'));
    }
  }
}
// Only the card state lives on the home page. Native Windows draws the
// material, and this optional preview is discarded on leaving its panel.
let systemGlassPage=null,systemGlassTimeout=null;
function syncSystemGlass(){
  const busy=['loading','saving','unavailable'].includes(state.systemGlassStatus);
  syncMusicDesktopControls(content,{enabled:state.systemGlass.enabled,pending:busy},'systemGlass-toggle');
  systemGlassPage?.sync(state.systemGlass,state.systemGlassStatus);
}
function requestSystemGlass(action,fields={}) {
  if(systemGlassTimeout!==null || (action!=='snapshot'&&['loading','unavailable'].includes(state.systemGlassStatus)))return;
  const fail=()=>{
    clearTimeout(systemGlassTimeout);systemGlassTimeout=null;
    state={...state,systemGlassStatus:'unavailable'};
    syncSystemGlass();
    if(!systemGlassPage)showNotice(t('系统玻璃未响应，请打开设置重试。','System glass did not respond. Open its settings to retry.'));
  };
  state={...state,systemGlassStatus:action==='snapshot'?'loading':'saving'};
  syncSystemGlass();
  systemGlassTimeout=setTimeout(fail,4500);
  if(!bridge.localFeature('systemGlass',action,fields))fail();
}
async function openSystemGlass(panel){
  try{
    const {mountSystemGlass}=await import('./system-glass.js');
    if(!panel.isConnected)return;
    systemGlassPage=mountSystemGlass(panel,requestSystemGlass);
    syncSystemGlass();
    requestSystemGlass('snapshot');
  }catch{
    if(panel.isConnected){
      panel.innerHTML=unavailablePage(t('系统玻璃','System glass'));
      showNotice(t('系统玻璃设置加载失败。','Could not load system glass settings.'));
    }
  }
}
async function openLyricSettings(panel) {
  try {
    const {mountLyricSettings}=await import('./lyric-overlay.js');
    if(!panel.isConnected)return;
    lyricPage=mountLyricSettings(panel,(action,fields)=>bridge.lyricOverlay(action,fields));
    lyricPage.load();
  } catch {
    if(panel.isConnected)panel.textContent=t('无法加载歌词设置，请重新打开此页。','Could not load lyrics settings. Reopen this page.');
  }
}
const todoBoards=mountTodoBoards(content,{bridge});
let islandNotificationTimeout=null;
function sendIslandNotificationCommand(command){
  const {action,...fields}=command;
  delete fields.version;delete fields.scope;
  if(action!=='snapshot'&&['loading','saving','unavailable'].includes(state.islandNotificationsStatus))return false;
  if(action==='snapshot'&&state.islandNotificationsStatus==='saving')return false;
  clearTimeout(islandNotificationTimeout);
  dispatch({type:'request',scope:'island-notifications',key:action});
  const sent=bridge.islandNotifications(action,fields);
  if(!sent){dispatch({type:'unavailable',scope:'island-notifications'});return false;}
  if(['loading','saving'].includes(state.islandNotificationsStatus))islandNotificationTimeout=setTimeout(()=>{
    islandNotificationTimeout=null;dispatch({type:'unavailable',scope:'island-notifications'});
  },5000);
  return true;
}
const unmountIslandNotifications=mountIslandNotifications(content,{getState:()=>state,send:sendIslandNotificationCommand});
const islandTools=mountIslandTools(content,{send:({version,scope,action,...fields})=>bridge.islandTools(action,fields)});
const unmountExpandedWidgets=mountExpandedWidgetPicker(content,{
  getState:()=>state,
  onChange:code=>request('dynamicIsland','expandedLayout',code),
});
function notify(title) {
  showNotice(t(`${title}暂未接入`,`${title} is not yet available`));
}
function showNotice(text, options) {
  notices.show(text, options);
}
let petTimeout=null;
function requestPet(action) {
  if(petTimeout!==null)return;
  const fail=()=>{
    clearTimeout(petTimeout);petTimeout=null;
    state={...state,bongoCatStatus:'unavailable'};
    syncPetCard(content,state);
  };
  state={...state,bongoCatStatus:action==='snapshot'?'loading':'saving'};
  syncPetCard(content,state);
  petTimeout=setTimeout(fail,12000);
  if(!bridge.localFeature('bongoCat',action))fail();
}
function toggleLocalFeature(id) {
  const status=id+'Status';
  if (!['mifi','middleClose'].includes(id) || ['loading','saving'].includes(state[status])) return;
  const enabled=!state[id].enabled;
  if(id==='mifi')return saveMifi(enabled?'enable':'disable',{enabled});
  if (!bridge.localFeature(id,enabled?'enable':'disable')) {
    showNotice(t('无法联系桌面服务，请重新打开 Lens。','Reopen Lens to reconnect to the desktop service.'));
    return;
  }
  state={...state,[status]:'saving'};
  syncMusicDesktopControls(content,{...state[id],pending:true},id+'-toggle');
}
function syncMifi() {
  componentSettings.syncScopes(['mifi'],state);
  applicationSettings.syncMifiButton();
  glass.sync();
}
function saveMifi(action,next) {
  if(['loading','saving','unavailable'].includes(state.mifiStatus))return;
  const fields=action==='material'?{value:next.material}:{};
  if(!bridge.localFeature('mifi',action,fields)) {
    showNotice(t('无法联系桌面服务，请重新打开 Lens。','Reopen Lens to reconnect to the desktop service.'));
    return;
  }
  state={...state,mifi:{...state.mifi,...next},mifiStatus:'saving'};
  syncMifi();
}
function setMifiButton(showButton) {
  saveMifi(showButton?'showButton':'hideButton',{showButton});
}
function setControlCenterMaterial(material) {
  if(['loading','saving'].includes(state.controlCenterStatus) ||
    (material!=='follow'&&material===state.controlCenter.material))return;
  if(!bridge.localFeature('controlCenter',material)) {
    showNotice(t('无法连接控制中心。','Could not connect to Control Center.'));
    return;
  }
  state={...state,controlCenterStatus:'saving'};
  syncDockControls(content,state);
}
const titlebar = mountTitlebar(
  document.querySelector("#titlebar"),
  bridge,
  notify,
  { onSettings: showApplicationSettings },
);
const applicationSettings = mountApplicationSettings(content, {
  bridge,
  diagnostics,
  getMifiButton:()=>({
    visible:state.mifi.showButton,
    busy:['loading','saving'].includes(state.mifiStatus),
  }),
  onMifiButtonChange:setMifiButton,
  getDiagnosticsContext: () => ({
    language: document.documentElement.lang || "zh-CN",
    view: state.view,
  }),
  onBack: () => dispatch({ type: "back" }),
  onLanguage: (language) => {
    setLanguage(language);
    document.documentElement.lang = language;
    titlebar.setLanguage(language);
    if (initialized && state.view !== "applicationSettings") render();
  },
});
function showApplicationSettings(section = "general") {
  applicationSettingsSection = ["general", "performance", "diagnostics"].includes(section) ? section : "general";
  if (state.view === "applicationSettings") applicationSettings.show(applicationSettingsSection);
  else dispatch({ type: "navigate", view: "applicationSettings" });
}
function openMusicDesktopSettings() {
  tab='settings';
  if(state.view==='musicDesktop')render();
  else dispatch({type:'navigate',view:'musicDesktop'});
  if(!musicDesktopState.pending)musicDesktopController.load();
}
function dispatch(event,afterRender) {
  if(event.type==='back'||(event.type==='navigate'&&state.view!==event.view)){
    const origin=state.view;
    interactionMotion.navigate(content,()=>{
      // Commit history with the selected page. A superseded snapshot must
      // not leave a phantom page in the back stack or replace a host route.
      if(state.view!==origin)return;
      updateState(event);
      afterRender?.();
    },event.type==='back');
  }else updateState(event);
}
function updateState(event) {
  const previousState=state;
  state = reduce(state, event);
  manager.changed(previousState.view,state.view,event.type);
  if(organizerTimer!==null&&state.organizerStatus!=='saving'){clearTimeout(organizerTimer);organizerTimer=null;}
  glass.sync();  // The glass controls follow the component's material.
  if(state.view==='desktopBeauty'&&state.dock!==previousState.dock)syncHomePreview(content,'dock',state);
  if((event.type==='host'&&event.message.type==='island-notifications-state')||
     (['request','unavailable'].includes(event.type)&&event.scope==='island-notifications')){
    if(event.type==='host'&&state.islandNotificationsStatus!=='saving'){clearTimeout(islandNotificationTimeout);islandNotificationTimeout=null;}
    syncIslandNotifications(content,state);unmountChoice.refresh();return;
  }
  if((event.type==='host'&&event.message.type==='dynamicIsland-state') ||
     (['request','unavailable'].includes(event.type)&&event.scope==='dynamicIsland')) {
    syncIslandControls(content,state);
    if(state.view==='desktopBeauty')syncHomePreview(content,'dynamicIsland',state);
    if(state.view==='desktopBeauty'||(state.view==='dynamicIsland'&&tab==='time'))syncTimeTimer();
    if(['error','unavailable','recovered'].includes(state.dynamicIslandStatus) &&
      !content.querySelector('[data-settings-scope="dynamicIsland"]'))showNotice(islandStatus(state));
    return;
  }
  if(event.type==='host' && event.message.type==='music-desktop-state') {
    musicDesktopController.receive(event.message);
    return;
  }
  if (event.type === "host" && event.message.type === "resource-snapshot") {
    return;
  }
  if (componentSettings.receive(event,previousState,state)) {
    return;
  } else if (event.type === "host" && event.message.type === "window") {
    app.classList.toggle("fullscreen", state.fullscreen);
    titlebar.update(state.fullscreen);
  } else if(state!==previousState) render();
}
function syncNotesControls() {
  syncMusicDesktopControls(content, state.notes, "notes-toggle");
}
// The notes window is native; the card shows whether it or the desktop note is open.
function receiveNotes(message) {
  state = {...state, notes:{enabled:message.enabled || message.windowOpen, pending:false}};
  syncNotesControls();
}
function render() {
  const selector=state.view==='widgets'?'.widget-catalog .CardGrid':
      state.view==='desktopBeauty'?'.ExperienceRoot:not(.widget-catalog) .CardGrid':null;
  const previousScroll=selector?content.querySelector(selector)?.scrollTop:0;
  interactionMotion.capture();
  linkPage?.dispose();linkPage=null;
  clipboardPage?.dispose();clipboardPage=null;
  systemGlassPage=null;
  lyricPage?.dispose();lyricPage=null;
  radialShortcut.cancel();
  dockSummonShortcut.cancel();
  if (state.view !== "applicationSettings") applicationSettings.hide();
  app.classList.toggle("fullscreen", state.fullscreen);
  titlebar.update(state.fullscreen);
  switch (state.view) {
    case "applicationSettings":
      applicationSettings.show(applicationSettingsSection);
      break;
    case "desktopBeauty":
      content.innerHTML = catalog(state, false, homeFilter);
      break;
    case "systemGlass":
      content.innerHTML='<div class="system-glass"></div>';
      openSystemGlass(content.firstElementChild);
      break;
    case "clipboard":
      content.innerHTML='<div class="ld-clipboard"></div>';
      openClipboard(content.firstElementChild);
      break;
    case "link":
      content.innerHTML='<div class="ld-link"></div>';
      openLink(content.firstElementChild);
      break;
    case "widgets":
      content.innerHTML = catalog({...state,musicDesktop:musicDesktopState}, true);
      break;
    case "dynamicIsland":
      content.innerHTML = componentSettings.render(state.view,{...state,...islandTools.getState()},tab);
      if(tab==='lyrics')openLyricSettings(content.querySelector('[data-lyric-overlay]'));
      break;
    case "musicDesktop":
      content.innerHTML = musicDesktopPage(musicDesktopState,tab);
      break;
    case "search":
      content.innerHTML = search({...state,musicDesktop:musicDesktopState});
      break;
    default: {
      const page=componentSettings.render(state.view,state,tab);
      if(page!==undefined){content.innerHTML=page;break;}
      const item = [...modules, ...widgets].find(item => item.title === unavailableTitle);
      content.innerHTML = unavailablePage(item ? localizedItem(item).title
        : unavailableTitle === "此功能" ? t("此功能","This feature") : unavailableTitle);
    }
  }
  componentSettings.syncScopes(['radial','dock','dynamicIsland','mifi','organizer',...(state.view==='weather'?['weather']:[])],state);
  if(previousScroll>0){
    const grid=content.querySelector(selector);
    if(grid)grid.scrollTop=previousScroll;
  }
  glass.sync();
  unmountChoice.refresh();
  updateVisibility();
}
function updateClock() {
  updateClockPreview(
    content.querySelector(".clock-preview"),
    state.clock.style,
    new Date(),
    state.clock,
  );
}
// Timers exist only while their surface is visible; no polling while minimized.
const clockTimer = createClockPreviewTimer(updateClock);
let islandTimeTimer=null;
function syncTimeTimer(){
  const island=state.dynamicIsland;
  const homeClock=state.view==='desktopBeauty'&&island.enabled&&homeFilter!=='off'&&!island.leftWidget&&!island.rightWidget;
  const showClock=state.visible&&!document.hidden&&(homeClock||state.view==='dynamicIsland'&&tab==='time')&&
    timeControls(island).enabled&&timeShowsClock(island);
  if(!showClock){clearInterval(islandTimeTimer);islandTimeTimer=null;}
  else if(islandTimeTimer===null){
    const tick=()=>updateIslandTime(content,state.dynamicIsland);
    tick();islandTimeTimer=setInterval(tick,1000);
  }
}
function updateVisibility() {
  islandTools.setVisible(state.view==='dynamicIsland'&&tab==='tools'&&state.visible&&!document.hidden);
  const visible = document.visibilityState === "visible" && state.visible;
  syncTimeTimer();
  if (!visible) radialShortcut.cancel();
  clockTimer.update({
    nativeVisible: state.visible,
    documentVisible: document.visibilityState === "visible",
    view: state.view,
    tab,
    previewOpen: !!content.querySelector(".clock-preview-disclosure")?.open,
  });
  app.classList.toggle("suspended", !visible);
}
function request(scope, key, ...values) {
  if ((scope === 'clock' ? state.status : state[`${scope}Status`]) === 'saving') return;
  if (['taskbar','minimize','radial','dock','dynamicIsland'].includes(scope) && state[`${scope}Status`]==='loading') return;
  if (bridge.send(scope, key, ...values))
    dispatch({ type: "request", scope, key, value:values[0] });
  else dispatch({ type: "unavailable", scope });
}
content.addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (!button || button.disabled || button.getAttribute('aria-disabled')==='true') return;
  notices.dismiss();
  if(button.dataset.homeFilter) {
    if(homeFilter===button.dataset.homeFilter)return;
    homeFilter=button.dataset.homeFilter;
    content.querySelectorAll('[data-home-filter]').forEach(item=>item.setAttribute('aria-pressed',String(item===button)));
    const grid=content.querySelector('.CardGrid');
    grid.scrollTop=0;
    syncTimeTimer();
    interactionMotion.reveal(grid);
  } else if (button.dataset.view) {
    tab = button.dataset.view === "todayTodo" ? "todo" : button.dataset.view === "dock" ? "dock" : "settings";
    dispatch({ type: "navigate", view: button.dataset.view });
  } else if (button.dataset.action === "back") {
    tab = "settings";
    dispatch({ type: "back" });
  } else if (button.dataset.open) {
    const id = button.dataset.open;
    if(id==="systemGlass"||id==="link"||id==="clipboard") {
      dispatch({type:'navigate',view:id});
    } else if(id==="mifi") {
      tab='settings';
      dispatch({type:'navigate',view:'mifi'});
    } else if(id==="middleClose") {
      tab='settings';
      dispatch({type:'navigate',view:'dock'});
    }
    else if(id==="music")openMusicDesktopSettings();
    else if(id==="notes"){if(!bridge.notes("openWindow"))showNotice(t("便签暂不可用","Notes are unavailable"));}
    else if (["widgets", "clock", "calendar", "performance", "pomodoro", "countdown", "moments", "spectrum", "almanac", "todayTodo", "weather","organizer","icons","taskbar","minimize","radial","dock","dynamicIsland"].includes(id)) {
      if(id==="dynamicIsland")tab="home";
      else if(id==="todayTodo")tab="todo";
      else if(id==="dock")tab="dock";
      else tab="settings";
      dispatch({ type: "navigate", view: id });
    }
    else {
      unavailableTitle =
        [...modules, ...widgets].find((i) => i.id === id)?.title || "此功能";
      dispatch({ type: "navigate", view: "unavailable" });
    }
  } else if (button.dataset.action==='organizer-toggle'&&!state.organizer.collections.length) {
    // Don't create an anonymous default group when the user enables an empty organizer.
    tab='settings';
    dispatch({type:'navigate',view:'organizer'},()=>content.querySelector('[data-org-name]')?.focus());
  } else if (button.dataset.action==='bongoCat-toggle') {
    requestPet(state.bongoCat.enabled?'disable':'enable');
  } else if (button.dataset.action==='paste-toggle') {
    requestLink('pasteHistory',{value:!state.clipboard.enabled});
  } else if (button.dataset.action==='link-toggle') {
    toggleLink();
  } else if (button.dataset.action === 'systemGlass-toggle') {
    requestSystemGlass('set',{key:'enabled',value:!state.systemGlass.enabled});
  } else if (button.dataset.action === "middleClose-toggle" || button.dataset.action === "mifi-toggle") {
    toggleLocalFeature(button.dataset.action.split('-')[0]);
  } else if (button.dataset.action==='mifi-open') {
    if(!bridge.localFeature('mifi','open'))showNotice(t('无法打开管理窗口。','Could not open the manager.'));
  } else if (button.dataset.action==='mifi-show-button') {
    setMifiButton(!state.mifi.showButton);
  } else if (button.dataset.mifiMaterial) {
    const material=button.dataset.mifiMaterial;
    if(material!==state.mifi.material)saveMifi('material',{material});
  } else if (button.dataset.action==='mifi-reset') {
    // The host resets appearance and sends back both material and glass snapshots.
    saveMifi('resetMaterial',{material:'liquid-glass'});
  } else if (button.dataset.controlCenterMaterial) {
    setControlCenterMaterial(button.dataset.controlCenterMaterial);
  } else if (button.dataset.action === "notes-toggle") {
    if (!state.notes.pending && bridge.notes("setActive", {value:!state.notes.enabled})) {
      state = {...state, notes:{...state.notes, pending:true}};
      syncNotesControls();
    }
  } else if(button.dataset.islandTime){
    const key=button.dataset.islandTime,value=Number(button.dataset.value);
    if(timeSelection(state.dynamicIsland,key,value))request('dynamicIsland',key,value);
  } else if(button.dataset.islandStyleWidget){
    if(islandStyleWidgets.includes(button.dataset.islandStyleWidget)){
      const changed=button.getAttribute('aria-pressed')!=='true';
      state={...state,islandStyleWidget:button.dataset.islandStyleWidget};syncIslandControls(content,state);
      if(changed)interactionMotion.reveal(content.querySelector('[data-island-style-cards]'));
    }
  } else if(button.dataset.islandClockStyle){
    const style=button.dataset.islandClockStyle;
    if(['simple','progress','digital','date','flip','pixel'].includes(style)&&style!==(state.dynamicIsland.clockStyle??'simple'))request('dynamicIsland','clockStyle',style);
  } else if(button.dataset.islandCalendarStyle){
    const style=button.dataset.islandCalendarStyle;
    if(['default','chinese-almanac'].includes(style)&&style!==(state.dynamicIsland.calendarStyle??'default'))request('dynamicIsland','calendarStyle',style);
  } else if (button.dataset.islandPreference) {
    const key=button.dataset.islandPreference;
    if(['material','size','animationSpeed','bounce'].includes(key)&&state.dynamicIsland[key]!==button.dataset.value)request('dynamicIsland',key,button.dataset.value);
  } else if (button.dataset.islandScreen!==undefined) {
    const screen=Number(button.dataset.islandScreen);
    if(Number.isInteger(screen)&&screen>=0&&screen<=64&&screen!==state.dynamicIsland.screen)request('dynamicIsland','screen',screen);
  } else if (button.dataset.islandExpansion) {
    const mode=button.dataset.islandExpansion;
    if(['click','hover'].includes(mode)&&state.dynamicIsland.hover!==(mode==='hover'))request('dynamicIsland','hover',mode==='hover');
  } else if (button.matches('button[data-island-shape]')) {
    if(button.dataset.islandShape!==state.dynamicIsland.shape)request('dynamicIsland','shape',button.dataset.islandShape);
  } else if (button.dataset.dockScreen!==undefined) {
    const screen=Number(button.dataset.dockScreen);
    if(Number.isInteger(screen)&&screen>=0&&screen<=state.dock.screenCount&&screen!==state.dock.screen)request('dock','screen',screen);
  } else if (button.dataset.dockRunningPreview!==undefined) {
    const preview=button.dataset.dockRunningPreview==='true';
    if(state.dock.showRunning&&preview!==state.dock.runningPreview)request('dock','runningPreview',preview);
  } else if (button.dataset.dockSummonMode) {
    const mode=button.dataset.dockSummonMode;
    if(state.dock.summonEnabled&&mode!==state.dock.summonMode)request('dock','summonMode',mode);
  } else if (button.dataset.dockMaterial) {
    if(button.dataset.dockMaterial!==state.dock.material)request('dock','material',button.dataset.dockMaterial);
  } else if (button.dataset.dockPosition) {
    if(button.dataset.dockPosition!==state.dock.positionMode)request('dock','positionMode',button.dataset.dockPosition);
  } else if (componentCommands.action(button.dataset.action)) return;
  else if (button.dataset.action === "music-toggle" || button.dataset.musicAction === "desktop-enabled")
    musicDesktopController.setEnabled(!musicDesktopState.enabled);
  else if (button.dataset.action === "clear") {
    const input = button.closest("form").querySelector("input");
    input.value = "";
    input.focus();
    button.hidden = true;
    if (state.view === "search") {
      dispatch({ type: "back" },()=>content.querySelector(".SearchInput")?.focus());
    }
  } else if (button.dataset.tab) {
    const changed=tab!==button.dataset.tab;
    tab = button.dataset.tab;
    render();
    if(changed)interactionMotion.reveal(content.querySelector('.settings-card'));
    if(state.view==='dynamicIsland'&&tab==='notifications')sendIslandNotificationCommand({version:1,scope:'island-notifications',action:'snapshot'});
  }
});
content.addEventListener("pointerdown", (event) => {
  if (event.button !== 0 || !isWindowDragTarget(event.target)) return;
  if (bridge.send("window", "drag")) event.preventDefault();
}, true);
content.addEventListener("input", (event) => {
  if(event.target.matches('[data-island-hover-delay]')){
    if(event.target.disabled||event.target.getAttribute('aria-disabled')==='true')syncIslandControls(content,state);
    else previewIslandHoverDelay(event.target,event.target.valueAsNumber);
    return;
  }
  if(componentCommands.input(event.target))return;
  if (event.target.matches(".SearchInput"))
    event.target.closest("form").querySelector(".SearchClear").hidden =
      !event.target.value;
});
content.addEventListener("submit", (event) => {
  if (!event.target.matches(".ModuleSearch")) return;
  event.preventDefault();
  const query = event.target.querySelector("input").value.trim();
  if (query) dispatch({ type: "navigate", view: "search", query });
  else if (state.view === "search") dispatch({ type: "back" });
});
content.addEventListener("change", (event) => {
  if(event.target.id==='dock-edge'){
    const edge=event.target.value;
    if(event.target.disabled||!['top','bottom','left','right'].includes(edge)){syncDockControls(content,state);return;}
    if(edge!==(state.dock.edge??'bottom'))request('dock','edge',edge);
    return;
  }
  if(event.target.matches('[data-island-hover-delay]')){
    const slider=event.target,value=slider.valueAsNumber;
    if(slider.disabled||slider.getAttribute('aria-disabled')==='true'||!validIslandHoverDelay(value)){syncIslandControls(content,state);return;}
    if(value!==(state.dynamicIsland.hoverDelayMs??300)){
      slider.dataset.submitted=String(value);request('dynamicIsland','hoverDelayMs',value);
    }
    return;
  }
  componentCommands.change(event.target);
});
// Native <details> toggle events do not bubble; capture also covers new pages.
content.addEventListener(
  "toggle",
  (event) => {
    if (event.target.matches(".clock-preview-disclosure")) updateVisibility();
  },
  true,
);
document.addEventListener("visibilitychange", updateVisibility);
const unsubscribe = bridge.subscribe((message) => {
  if(message.type==='manager-change'){
    if(!message.saved)showNotice(t('设置未生效，请检查模块状态。','Change failed. Check the module status.'));
    return;
  }
  if (message.type?.startsWith("wallpaper-")) return;
  if (message.type==='home-backdrop-state') { applicationSettings.handleMessage(message); return; }
  if(message.type==='bongoCat-state'){
    clearTimeout(petTimeout);petTimeout=null;
    state={...state,bongoCat:message,bongoCatStatus:message.error?'error':'ready'};
    syncPetCard(content,state);
    return;
  }
  if(message.type==='clipboard-count'){
    clipboardPage?.updateCount(message.count);
    return;
  }
  if(message.type==='link-state'){
    const requested=state.linkStatus==='saving';
    clearTimeout(linkTimeout);linkTimeout=null;
    state={...state,link:{enabled:message.enabled},linkStatus:'ready',
      clipboard:{enabled:message.pasteHistory===true},
      clipboardStatus:typeof message.pasteHistory==='boolean'?'ready':'unavailable'};
    syncLinkCard();linkPage?.sync(message);clipboardPage?.sync(message);
    if(message.error?.startsWith('paste')){
      if(requested&&!clipboardPage)showNotice(t('剪贴板设置未能应用，请在剪贴板中重试。','Open Clipboard and try again.'));
    }else if(message.error&&!linkPage&&!clipboardPage&&(requested||message.error==='stopped'))
      showNotice(t('请打开互联查看风传的运行状态。','Open Link to check the WindSend status.'));
    return;
  }
  if(message.type==='system-glass-state'){
    const requested=state.systemGlassStatus==='saving';
    clearTimeout(systemGlassTimeout);systemGlassTimeout=null;
    state={...state,systemGlass:message,systemGlassStatus:message.error?'error':'ready'};
    syncSystemGlass();
    if(requested&&message.error&&!systemGlassPage)showNotice(t('系统玻璃设置未保存，请检查数据目录权限。','System glass could not save these settings. Check the data folder.'));
    return;
  }
  if(message.type==='lyric-overlay-state'){lyricPage?.receive(message);return;}
  interactionMotion.capture();
  if (message.type==='controlCenter-state') {
    const requested=state.controlCenterStatus==='saving';
    state={...state,controlCenter:message,controlCenterStatus:message.error?'error':'ready'};
    if(requested && message.error)showNotice(t('控制中心材质未保存，请检查数据目录权限。','Could not save the Control Center material. Check the data folder.'));
    else if(requested && message.material==='follow')glass.reset('controlCenter');
    syncDockControls(content,state);
    glass.sync();
    return;
  }
  if (message.type==='mifi-state' || message.type==='middleClose-state') {
    const id=message.type.split('-')[0];
    const requested=state[id+'Status']==='saving';
    const next=id==='mifi'?{material:'liquid-glass',showButton:true,...message}:message;
    state={...state,[id]:next,[id+'Status']:message.error?'error':'ready'};
    if(id==='mifi')syncMifi();
    else syncMusicDesktopControls(content,{...message,pending:false},id+'-toggle');
    if(id==='middleClose'&&message.error==='runtime'){
      showNotice(t('Windows 任务栏中键操作暂不可用，请重新开启后再试。','Middle-click is unavailable on the Windows taskbar. Try enabling it again.'));
    }else if (message.error && requested) showNotice(message.error==='save'
      ? t('设置未保存，请检查数据目录权限。','Cannot save this preference. Check the data folder.')
      : t('无法显示 WiFi 卡片，请检查桌面图层。','Unable to display the WiFi desktop card.'));
    else if (requested && id==='middleClose' && message.enabled && !state.dock.enabled)
      showNotice(t('已开启 Windows 任务栏中键关闭窗口。','Middle-click to close is enabled on the Windows taskbar.'));
    return;
  }
  if(message.type==='island-tools-state') {
    state={...state,islandTools:message,islandToolsStatus:message.error?'error':'ready'};
    islandTools.receive(message);return;
  }
  if(message.type==='glass-settings-state'){glass.receive(message);return;}
  if(message.type==='dynamicIsland-preview')return;
  if(message.type==='todo-board-state'){todoBoards.receive(message);return;}
  if (DIAGNOSTICS_ENABLED) {
  const previousEvents=new Set(diagnosticsRecorder.list().map(event=>
    `${event.type}|${event.firstAt}|${JSON.stringify(event.details)}`));
  const previousNativeEvents=new Set(diagnosticsRecorder.native().events.map(event=>
    `${event.module||''}|${event.kind}|${event.firstAt||event.at}|${event.error||''}|${event.expected||''}|${event.actual||''}`));
  diagnosticsRecorder.record(message);
  const newLocalIssue=diagnosticsRecorder.list().find(event=>{
    const key=`${event.type}|${event.firstAt}|${JSON.stringify(event.details)}`;
    return !previousEvents.has(key) &&
      (event.details?.error||event.details?.catalogError||event.details?.kind==='effect-mismatch');
  });
  const newNativeIssue=diagnosticsRecorder.native().events.find(event=>{
    if(event.kind!=='error'&&event.kind!=='effect-mismatch')return false;
    const key=`${event.module||''}|${event.kind}|${event.firstAt||event.at}|${event.error||''}|${event.expected||''}|${event.actual||''}`;
    return !previousNativeEvents.has(key);
  });
  let showedMismatchNotice=false;
  if(message.type==='diagnostics-state'||message.type?.endsWith('-state')) {
    const current=diagnosticsRecorder.mismatches();
    const currentKeys=new Set(current.map(item=>JSON.stringify([item.component,item.expected,item.actual])));
    const newlyDetected=[];
    for(const mismatch of current) {
      const key=JSON.stringify([mismatch.component,mismatch.expected,mismatch.actual]);
      if(!announcedDiagnosticMismatches.has(key)) {
        announcedDiagnosticFaults.add([mismatch.component,'effect-mismatch',mismatch.expected,mismatch.actual].join('|'));
        newlyDetected.push(mismatch);
      }
      announcedDiagnosticMismatches.add(key);
    }
    if(newlyDetected.length) {
      showedMismatchNotice=true;
      const mismatch=newlyDetected[0];
      const component=({dock:'Dock',taskbar:t('任务栏','Taskbar')})[mismatch.component]||mismatch.component;
      showNotice(newlyDetected.length>1
        ? t(`诊断发现 ${newlyDetected.length} 个效果不一致，包括 ${component}（当前状态：${mismatch.actual}）`,
          `Diagnostics found ${newlyDetected.length} effect mismatches, including ${component} (observed: ${mismatch.actual}).`)
        : t(`诊断发现 ${component} 已启用，但当前状态与预期不符（${mismatch.actual}）`,
          `Diagnostics found ${component} enabled, but its observed state differs from the expected effect (${mismatch.actual}).`));
    }
    for(const key of [...announcedDiagnosticMismatches])if(!currentKeys.has(key))announcedDiagnosticMismatches.delete(key);
    for(const key of [...announcedDiagnosticFaults]) {
      const parts=key.split('|');
      if(parts[1]==='effect-mismatch'&&!currentKeys.has(JSON.stringify([parts[0],parts[2],parts[3]])))
        announcedDiagnosticFaults.delete(key);
    }
  }
  const issue=newLocalIssue ? {
    module:newLocalIssue.type.replace(/-state$/,''),kind:newLocalIssue.details?.kind||'error',
    expected:newLocalIssue.details?.expected||'',actual:newLocalIssue.details?.actual||'',
    error:newLocalIssue.details?.error||newLocalIssue.details?.catalogError||newLocalIssue.details?.status||'',
  } : newNativeIssue;
  const issueKey=issue?(issue.kind==='effect-mismatch'
    ? [issue.module||'',issue.kind||'',issue.expected||'',issue.actual||''].join('|')
    : [issue.module||'',issue.kind||'',issue.expected||'',issue.actual||'',issue.error||''].join('|')):'';
  if(issue&&!showedMismatchNotice&&!announcedDiagnosticFaults.has(issueKey)) {
    announcedDiagnosticFaults.add(issueKey);
    showNotice(t('Lens 发现组件运行异常，诊断记录已保存。打开“诊断与维护”查看详情。',
      'Lens detected a component fault and saved diagnostic details. Open Diagnostics & maintenance to review them.'));
  }
  if(message.type==='diagnostics-state'&&diagnosticsRecorder.native().events.length===0&&
      diagnosticsRecorder.native().mismatches.length===0)announcedDiagnosticFaults.clear();
  }
  if (message.type === "notes-state") {
    receiveNotes(message);
    return;
  }
  if (applicationSettings.handleMessage(message)) return;
  if (message.type === "navigate") {
    interactionMotion.stopNavigation();
    if (message.page === "applicationSettings") {
      showApplicationSettings(message.section);
      return;
    }
    if(message.page==="music") {
      if(message.section==="desktop")openMusicDesktopSettings();
      return;
    }
    const isIsland=message.page==='dynamicIsland';
    const showIslandNotifications=isIsland&&message.section==='notifications';
    const showLyrics=isIsland&&message.section==='lyrics';
    const showIslandStyle=isIsland&&islandStyleWidgets.includes(message.section);
    const previousView=state.view,previousTab=tab;
    tab = isIsland ? (message.section==='time' ? 'time' : showLyrics ? 'lyrics' : showIslandNotifications ? 'notifications' : 'home') : message.page==="todayTodo" ? "todo" : message.page==="dock" ? "dock" : "settings";
    if(showIslandStyle)state={...state,islandStyleWidget:message.section};
    if (state.view !== message.page) {
      state = {...state, view:message.page, history:["icons","taskbar","minimize","radial","dock","dynamicIsland","mifi","organizer","widgets","systemGlass","link","clipboard"].includes(message.page)?["desktopBeauty"]:["desktopBeauty","widgets"]};
    }
    render();
    if(showIslandNotifications)sendIslandNotificationCommand({version:1,scope:'island-notifications',action:'snapshot'});
    if(showIslandStyle)content.querySelector('[data-island-styles]')?.scrollIntoView({block:'nearest'});
    if(previousView!==state.view||previousTab!==tab)interactionMotion.reveal(content.querySelector('.settings-card')||content);
    if(message.page==='radial'&&message.section==='shortcut')radialShortcut.start({waitForState:true});
  } else if (message.type === "visibility") {
    state = reduce(state, { type: "host", message });
    updateVisibility();
    if (!message.visible && state.visible === false &&
      state.visibilityGeneration === message.generation)
      visibilityCleanup.acknowledge(message.generation);
  } else dispatch({ type: "host", message });
});
window.addEventListener("beforeunload", () => {
  clearTimeout(petTimeout);
  clearTimeout(systemGlassTimeout);
  clearTimeout(linkTimeout);linkPage?.dispose();clipboardPage?.dispose();
  lyricPage?.dispose();
  islandTools.dispose();glass.dispose();
  clearTimeout(islandNotificationTimeout);unmountIslandNotifications();
  interactionMotion.dispose();
  unmountExpandedWidgets();
  todoBoards.dispose();
  notices.dispose();
  musicDesktopController.dispose();
  unmountSelect();
  clearTimeout(organizerTimer);unmountOrganizerTitleEditor();
  unmountChoice();
  unmountRanges();
  radialShortcut.dispose();
  clearInterval(islandTimeTimer);
  clockTimer.dispose();
  dockSummonShortcut.dispose();
  applicationSettings.dispose();
  titlebar.dispose();
  unsubscribe();
});
if(manager.list==='widgets')state=reduce(state,{type:'navigate',view:'widgets'});
render();
manager.restore(content.querySelector('.CardGrid'));
initialized = true;
prepareInitialView(content).then(() => {
  if (!bridge.send("ready")) dispatch({ type: "unavailable", scope:"all" });
  else {
    applicationSettings.requestSnapshot();
    if(state.controlCenterStatus==='loading')bridge.localFeature('controlCenter','snapshot');
    if(state.bongoCatStatus==='loading')requestPet('snapshot');
    if(state.systemGlassStatus==='loading')requestSystemGlass('snapshot');
    if(state.linkStatus==='loading')requestLink('snapshot');
  }
}).catch(() => {
  // Keep the native startup deadline active; its visible error path handles
  // missing local assets instead of declaring an incomplete first page ready.
  showNotice(t("桌面美化资源加载失败，请检查安装包内的界面资源。","Could not load desktop resources. Check the UI resources in the installation package."));
});
