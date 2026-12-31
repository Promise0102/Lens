import {titlebarBackIcon} from './dom.js';
import {syncSettingsControlBusy,syncSettingsPending} from './settings-frame.js';
import {validApplicationSettingsState} from './settings-account-protocol.js';
import {DIAGNOSTICS_ENABLED} from './diagnostics.js';
import {settingsRange} from './settings-range.js';
import {mountInterfaceScaleControl} from './interface-scale-control.js';
import {mountHomeBackdrop} from './home-backdrop.js';
import {addTraditionalLabels} from './localization.js';

export {validApplicationSettingsState as isApplicationSettingsSnapshot};

const sections=['general','background','performance',...(DIAGNOSTICS_ENABLED?['diagnostics']:[])];
const defaultPerformanceSettings={fullscreenBehavior:'pause',focusBehavior:'ignore',batteryBehavior:'ignore',
  powerSaverBehavior:'ignore',remoteDesktopBehavior:'pause',restartAfterLockScreen:false,
  displayPausePolicy:'per-display',algorithm:'grid'};
const text={
  'zh-CN':{
    settings:'设置',categories:'设置分类',back:'返回',general:'通用',background:'背景',performance:'性能设置',autostart:'开机启动',diagnostics:'诊断与维护',
    language:'语言',languageDescription:'选择 Lens 的显示语言。',
    interfaceScale:'界面缩放',interfaceScaleRatio:'缩放比例',
    backdropMaterial:'背景材质',backdropLiquid:'液态玻璃',backdropFrosted:'磨砂玻璃',backdropAcrylic:'亚克力',backdropClear:'透明',
    backdrop:'背景透明度',backdropDefault:'恢复默认',backdropHint:'100% 时完整显示所选材质，0% 时显示纯色。仅影响 Lens 首页和设置页，不会更改桌面壁纸。',
    backdropPreview:'棋盘格表示透明区域',backdropSolid:'纯色背景',backdropRetry:'重试',
    backdropSave:'未能保存背景设置，已恢复原值。',backdropOffline:'暂时无法读取背景设置。',
    interfaceScaleDescription:'等比例调整管理界面的窗口、文字和控件大小，默认 75%。',
    pauseWhenFullscreen:'其他应用全屏时',pauseWhenFocused:'其他应用获得焦点时',pauseOnBattery:'使用电池供电时',
    pauseInPowerSaver:'Windows 节能模式开启时',pauseInRemoteDesktop:'使用远程桌面时',resumeAfterLock:'从锁屏返回后恢复壁纸',
    displayPausePolicy:'暂停范围',pauseAlgorithm:'暂停算法',pause:'暂停壁纸',ignore:'继续播放',
    perDisplay:'每个屏幕分别判断',allDisplays:'任一屏幕触发时暂停全部屏幕',
    algorithmForeground:'前台应用',algorithmAll:'所有应用',algorithmGrid:'Grid 网格',
    pauseDesktop:'暂停桌面渲染',keepDesktop:'保持桌面渲染',
    fullscreenHint:'使用 SnowShot 截图时，Lens 会继续渲染桌面。普通窗口完全遮住组件时，该组件仍会暂停绘制以节省资源。',
    wallpaperPresets:'动态壁纸播放预设',performanceDescription:'本版未启用动态壁纸。以下选项只保存预设，暂不生效。',
    autostartLabel:'开机时自动启动 Lens',
    mifiButtonLabel:'显示 WiFi 管理按钮',
    mifiButtonHint:'隐藏后，仍可右键点击桌面卡片，从菜单打开管理窗口。',
    dataFolder:'用户数据目录',dataFolderDescription:'更改后，完全退出 Lens 再启动即可迁移设置、待办等数据。',
    dataFolderPending:'完全退出 Lens 再启动后，设置、待办等数据将迁移到：{path}',
    dataFolderCancel:'重新选择当前目录可取消迁移。',
    'data-directory-invalid':'请选择有效文件夹，不能选择磁盘根目录或与当前目录互相包含的文件夹。',
    'data-directory-unwritable':'无法写入所选目录，请选择有写入权限的文件夹。',
    'data-directory-unavailable':'原数据目录暂时不可用，本次使用备用目录。请检查原目录所在的磁盘，完全退出 Lens 后再启动。',
    'data-directory-conflict':'目标目录已有同名数据，请选择空文件夹。',
    'data-directory-save':'无法保存目录更改，请重试。',
    'data-move':'数据迁移失败，仍在使用原目录。请重新选择文件夹。',
    changeFolder:'更改…',
    loading:'正在读取设置...',saving:'正在保存...',
    save:'保存失败，已恢复此前设置，请重试。',network:'网络连接失败，请稍后重试。',startupError:'开机启动设置保存失败，请重试。',
    unavailable:'宿主未连接，设置未保存。',unsupported:'此操作暂不可用。',failure:'操作失败，请重试。',
    readError:'设置读取失败，请重试。',balancedError:'壁纸播放策略应用失败，请重试。',balancedRollback:'壁纸播放策略恢复失败，请重试。',
    performanceError:'性能设置应用失败，请重试。',performanceRollback:'性能设置恢复失败，请重试。',
    startupRollback:'开机启动设置恢复失败，请重试。',
    startupConflict:'检测到其他安装目录或未知启动项，未作更改。',
    diagnosticDescription:'Lens会自动记录各模块的错误状态；你只需在需要时补充现象，再复制或导出诊断摘要。',
    diagnosticPrivacy:'运行摘要自动保存在本机，复制或导出后由你决定是否分享，不会自动上传。窗口和运行状态不能证明每个像素都已正确显示。',
    diagnosticSummary:'问题描述（可选）',diagnosticSummaryPlaceholder:'如果愿意，可以补充你看到的现象',
    diagnosticCopy:'复制诊断摘要',diagnosticExport:'导出诊断包',
    diagnosticClear:'清除本地记录',diagnosticEvents:'已记录 {count} 条运行事件',diagnosticNative:'原生诊断：{status}',
    diagnosticMismatch:'检测到 {count} 个效果不一致',diagnosticFault:'检测到 {count} 个原生故障',
    diagnosticNativeReady:'正常记录中',diagnosticNativeMemory:'仅保存在当前进程',diagnosticNativeUnavailable:'暂不可用',diagnosticNativeFailed:'本地记录失败',
    diagnosticMismatchDetail:'{component}：预期 {expected}，当前 {actual}{reason}',
    diagnosticFaultDetail:'{component}：{code}{message}{count}',diagnosticReason:'（{reason}）',diagnosticFaultMessage:'（{message}）',diagnosticRepeat:'，重复 {count} 次',
    diagnosticCopied:'诊断摘要已复制，可直接发给 AI 或开发者。',
    diagnosticExported:'诊断包已导出。',diagnosticCleared:'本地诊断记录已清除。',diagnosticClearFailed:'原生记录暂不可清除，请稍后重试。',
    diagnosticClearConfirm:'确定清除问题记录和运行事件吗？',
  },
  en:{
    settings:'Settings',categories:'Settings categories',back:'Back',general:'General',background:'Background',performance:'Performance',autostart:'Startup',diagnostics:'Diagnostics & maintenance',
    language:'Language',languageDescription:'Choose the display language for Lens.',
    interfaceScale:'Interface scale',interfaceScaleRatio:'Scale',
    backdropMaterial:'Background material',backdropLiquid:'Liquid glass',backdropFrosted:'Frosted glass',backdropAcrylic:'Acrylic',backdropClear:'Transparent',
    backdrop:'Background transparency',backdropDefault:'Restore default',backdropHint:'100% shows the full material. 0% shows a solid color. This only affects the Lens home and settings pages. Your desktop wallpaper stays unchanged.',
    backdropPreview:'Checkerboard indicates transparency',backdropSolid:'Solid color',backdropRetry:'Retry',
    backdropSave:'Could not save. The previous value has been restored.',backdropOffline:'Background settings are unavailable.',
    interfaceScaleDescription:'Scale the manager window, text and controls together. Default: 75%.',
    pauseWhenFullscreen:'When another app is fullscreen',pauseWhenFocused:'When another app is in focus',pauseOnBattery:'When running on battery',
    pauseInPowerSaver:'When Windows Energy Saver is on',pauseInRemoteDesktop:'When using Remote Desktop',resumeAfterLock:'Resume wallpaper after unlocking',
    displayPausePolicy:'Pause scope',pauseAlgorithm:'Pause algorithm',pause:'Pause wallpaper',ignore:'Keep playing',
    perDisplay:'Handle each display separately',allDisplays:'Pause all displays when any display triggers',
    algorithmForeground:'Foreground app',algorithmAll:'All apps',algorithmGrid:'Grid',
    pauseDesktop:'Pause desktop rendering',keepDesktop:'Keep rendering the desktop',
    fullscreenHint:'Lens keeps rendering the desktop during SnowShot captures. Widgets still pause to save resources when ordinary windows fully cover them.',
    wallpaperPresets:'Live wallpaper presets',performanceDescription:'Live wallpapers are disabled in this edition. The settings below are saved for later and have no effect yet.',
    autostartLabel:'Start Lens with Windows',
    mifiButtonLabel:'Show WiFi management button',
    mifiButtonHint:'When hidden, you can still right-click the desktop card and open the management window from its menu.',
    dataFolder:'User data folder',dataFolderDescription:'After changing the folder, fully quit and restart Lens to move your settings, tasks and related data.',
    dataFolderPending:'Once you fully quit and restart Lens, your settings, tasks and related data will move to: {path}',
    dataFolderCancel:'Select the current folder again to cancel the move.',
    'data-directory-invalid':'Choose a valid folder other than a drive root, a parent of the current folder or a folder inside it.',
    'data-directory-unwritable':'Lens cannot write to this folder. Choose a folder with write access.',
    'data-directory-unavailable':'Your configured data folder is temporarily unavailable. Lens is using a fallback folder for this session. Check the original drive, then fully quit and restart Lens.',
    'data-directory-conflict':'The destination already contains data with the same name. Choose an empty folder.',
    'data-directory-save':'Could not save the folder change. Please try again.',
    'data-move':'The move failed. Lens is still using the original folder. Please choose a folder again.',
    changeFolder:'Change…',
    loading:'Loading settings...',saving:'Saving...',
    save:'Could not save. Your previous settings have been restored.',network:'Network connection failed. Please try again.',
    startupError:'Could not save the startup setting. Please try again.',unavailable:'The host is disconnected. Settings were not saved.',
    unsupported:'This operation is currently unavailable.',failure:'The operation failed. Please try again.',
    readError:'Could not read the settings. Please try again.',balancedError:'Could not apply the wallpaper playback policy.',
    balancedRollback:'Could not restore the wallpaper playback policy.',performanceError:'Could not apply the performance settings.',
    performanceRollback:'Could not restore the performance settings.',startupRollback:'Could not restore the startup setting.',
    startupConflict:'A startup entry belongs to another installation or is unrecognized. It has not been changed.',
    
    diagnosticDescription:'Lens records module health and error states automatically. Add a note only if you want, then copy or export the redacted summary.',
    diagnosticPrivacy:'Runtime summaries are stored locally. You choose whether to share an export; nothing is uploaded automatically. Window and runtime state cannot prove every pixel is rendered correctly.',
    diagnosticSummary:'Additional description (optional)',diagnosticSummaryPlaceholder:'Add what you saw if you want to provide more context',
    diagnosticCopy:'Copy diagnostic summary',diagnosticExport:'Export diagnostic package',
    diagnosticClear:'Clear local records',diagnosticEvents:'{count} runtime events recorded',diagnosticNative:'Native diagnostics: {status}',
    diagnosticMismatch:'{count} effect mismatches detected',diagnosticFault:'{count} native faults detected',
    diagnosticNativeReady:'Recording normally',diagnosticNativeMemory:'Current process only',diagnosticNativeUnavailable:'Unavailable',diagnosticNativeFailed:'Local recording failed',
    diagnosticMismatchDetail:'{component}: expected {expected}, observed {actual}{reason}',
    diagnosticFaultDetail:'{component}: {code}{message}{count}',diagnosticReason:' ({reason})',diagnosticFaultMessage:' ({message})',diagnosticRepeat:'; repeated {count} times',
    diagnosticCopied:'Diagnostic summary copied. You can send it to the developer or AI.',
    diagnosticExported:'Diagnostic package exported.',diagnosticCleared:'Local diagnostic records cleared.',
    diagnosticClearFailed:'Native records could not be cleared. Try again later.',diagnosticClearConfirm:'Clear the issue note and runtime events?',
  },
};
addTraditionalLabels(text);
const errorKeys={
  save:'save',storage:'save',language:'save','balanced-mode':'save','preferences-save':'save',
  'preferences-read':'readError','preferences-load':'readError','preferences-invalid':'readError','preferences-version':'readError','not-restored':'readError',
  autostart:'startupError',startup:'startupError','autostart-read':'startupError','autostart-write':'startupError',
  'autostart-command':'startupError','autostart-rollback':'startupRollback','balanced-runtime':'balancedError','balanced-rollback':'balancedRollback',
  'performance-runtime':'performanceError','performance-rollback':'performanceRollback',
  'autostart-conflict':'startupConflict',
  'startup-read':'startupError','startup-write':'startupError','startup-rollback':'startupRollback',
  network:'network',unavailable:'unavailable',unsupported:'unsupported',
};
// 与原 SettingsWindow 相同的 Font Awesome 图标路径。
const icon=(name,path,width=512)=>`<svg data-icon="${name}" viewBox="0 0 ${width} 512" aria-hidden="true"><path fill="currentColor" d="${path}"/></svg>`;
const sectionIcon={
  background:icon('image','M64 48h384a64 64 0 0 1 64 64v288a64 64 0 0 1-64 64H64a64 64 0 0 1-64-64V112a64 64 0 0 1 64-64zm0 48a16 16 0 0 0-16 16v266l90-105a24 24 0 0 1 36 0l51 58 98-128a24 24 0 0 1 38 0l103 135V112a16 16 0 0 0-16-16H64zm128 86a40 40 0 1 1-80 0 40 40 0 0 1 80 0z'),
  general:icon('sliders','M32 64C14.3 64 0 78.3 0 96s14.3 32 32 32l86.7 0c12.3 28.3 40.5 48 73.3 48s61-19.7 73.3-48L480 128c17.7 0 32-14.3 32-32s-14.3-32-32-32L265.3 64C253 35.7 224.8 16 192 16s-61 19.7-73.3 48L32 64zm0 160c-17.7 0-32 14.3-32 32s14.3 32 32 32l246.7 0c12.3 28.3 40.5 48 73.3 48s61-19.7 73.3-48l54.7 0c17.7 0 32-14.3 32-32s-14.3-32-32-32l-54.7 0c-12.3-28.3-40.5-48-73.3-48s-61 19.7-73.3 48L32 224zm0 160c-17.7 0-32 14.3-32 32s14.3 32 32 32l54.7 0c12.3 28.3 40.5 48 73.3 48s61-19.7 73.3-48L480 448c17.7 0 32-14.3 32-32s-14.3-32-32-32l-246.7 0c-12.3-28.3-40.5-48-73.3-48s-61 19.7-73.3 48L32 384z'),
  performance:icon('gauge','M256 8C119 8 8 119 8 256c0 61.4 22.3 117.6 59.2 161.1 5.3 6.3 13.1 9.9 21.3 9.9h31.1c11.5 0 20.9-9.3 20.9-20.9 0-5.5-2.2-10.7-6-14.6C105.3 359.3 88 309.3 88 256c0-92.6 75.4-168 168-168s168 75.4 168 168c0 53.3-17.3 103.3-46.5 135.5-3.8 3.9-6 9.1-6 14.6 0 11.5 9.3 20.9 20.9 20.9h31.1c8.2 0 16-3.6 21.3-9.9C489.7 373.6 512 317.4 512 256 512 119 401 8 256 8zM224 288a64 64 0 1 0 64-64 64 64 0 0 0-64 64zm167.8-104.2a16 16 0 0 0-22.6 0l-46.3 46.3a80 80 0 0 1 22.6 22.6l46.3-46.3a16 16 0 0 0 0-22.6z'),
  autostart:icon('rocket','M128 320L24.5 320c-24.9 0-40.2-27.1-27.4-48.5L50 183.3C58.7 168.8 74.3 160 91.2 160l95 0c76.1-128.9 189.6-135.4 265.5-124.3 12.8 1.9 22.8 11.9 24.6 24.6 11.1 75.9 4.6 189.4-124.3 265.5l0 95c0 16.9-8.8 32.5-23.3 41.2l-88.2 52.9c-21.3 12.8-48.5-2.6-48.5-27.4L192 384c0-35.3-28.7-64-64-64l-.1 0zM400 160a48 48 0 1 0 -96 0 48 48 0 1 0 96 0z'),
  diagnostics:icon('wrench','M497.9 115.7c-13.1-13.1-34.4-13.1-47.5 0l-59.1 59.1-44.1-44.1 59.1-59.1c13.1-13.1 13.1-34.4 0-47.5-57.6-57.6-151-57.6-208.6 0-37.8 37.8-50.2 91.7-37.3 140.3L29.8 334.9c-39.7 39.7-39.7 104 0 143.7s104 39.7 143.7 0l170.5-170.5c48.6 12.9 102.5.5 140.3-37.3 57.6-57.6 57.6-151 0-208.6zM125.6 435.8c-16 0-29-13-29-29s13-29 29-29 29 13 29 29-13 29-29 29z'),
};

export function mountApplicationSettings(host,{bridge,onBack=()=>{},onLanguage=()=>{},
  getMifiButton=()=>({visible:true,busy:true}),onMifiButtonChange=()=>{},
  diagnostics=null,getDiagnosticsContext=()=>({})}={}) {
  const doc=host.ownerDocument,root=doc.createElement('div');
  root.className='application-settings';root.dataset.applicationSettings='';
  root.innerHTML=`<button type="button" class="settings-side-nav__back settings-side-nav__back--titlebar" data-settings-back>${titlebarBackIcon}</button><aside class="application-settings__nav settings-side-nav"><div class="application-settings__title-row">
    <h1 class="settings-side-nav__title" data-settings-text="settings"></h1></div>
    <nav class="settings-side-nav__links">${sections.map(section=>`<button type="button" data-settings-section="${section}">${sectionIcon[section]}<span class="settings-side-nav__label" data-settings-text="${section}"></span></button>`).join('')}</nav></aside>
    <section class="application-settings__content"><h2 data-settings-heading></h2>
    <div class="application-settings__body"><div class="application-settings__panel" data-settings-panel="general">
    <div class="application-settings__fields"><label class="application-settings__field"><span class="application-settings__label" data-settings-text="language"></span>
    <select data-setting="language"><option value="zh-CN">简体中文</option><option value="zh-TW">繁體中文</option><option value="en">English</option></select></label>
    <div class="application-settings__field"><label class="application-settings__switch-row"><span class="application-settings__label" data-settings-text="autostartLabel"></span>
    <input type="checkbox" role="switch" data-setting="autostart"></label></div>
    <div class="application-settings__field"><label class="application-settings__switch-row"><span class="application-settings__label" data-settings-text="mifiButtonLabel"></span>
    <input type="checkbox" role="switch" data-setting="mifiButton" aria-describedby="mifi-button-hint" checked></label>
    <p id="mifi-button-hint" class="application-settings__description" data-settings-text="mifiButtonHint"></p></div>
    <div class="application-settings__field" data-interface-scale-control>
    <div class="application-settings__label" data-settings-text="interfaceScale"></div>
    ${settingsRange('application-interface-scale','缩放比例',75,50,75,'%',true,'app-settings','interfaceScale')}</div>
    <div class="application-settings__field"><div class="application-settings__label" data-settings-text="dataFolder"></div>
    <div class="application-settings__path-row"><code class="application-settings__path" data-settings-path="data">—</code>
    <button type="button" class="application-settings__path-button" data-settings-action="chooseDataDirectory" data-settings-text="changeFolder"></button></div>
    <p class="application-settings__message error" data-directory-error role="alert" hidden></p>
    <div class="application-settings__description application-settings__directory-note" role="status">
    <div data-directory-notice></div><div data-settings-text="dataFolderCancel" hidden></div></div></div>
    </div></div>
    <div class="application-settings__panel" data-settings-panel="background" hidden>
    <div class="application-settings__field home-backdrop" data-home-backdrop>
      <div class="home-backdrop__preview" aria-hidden="true">
        <div class="home-backdrop__tiles">
          <i><span class="home-backdrop__dock">${'<em></em>'.repeat(7)}</span></i>
          <i><span class="home-backdrop__island">12:08:36</span></i>
          ${'<i></i>'.repeat(10)}
        </div>
        <span><b data-settings-text="backdropPreview"></b><b data-settings-text="backdropSolid"></b></span>
      </div>
      <div class="home-backdrop__body">
        <div class="home-backdrop__header">
          <span id="home-material-label" class="application-settings__label" data-settings-text="backdropMaterial"></span>
          <button type="button" data-home-reset data-settings-text="backdropDefault" disabled></button>
        </div>
        <div class="island-appearance__segments home-backdrop__materials" role="group" aria-labelledby="home-material-label">
          <button type="button" data-home-material="liquid-glass" data-settings-text="backdropLiquid" disabled></button>
          <button type="button" data-home-material="frosted-glass" data-settings-text="backdropFrosted" disabled></button>
          <button type="button" data-home-material="acrylic" data-settings-text="backdropAcrylic" disabled></button>
          <button type="button" data-home-material="none" data-settings-text="backdropClear" disabled></button>
        </div>
        <label class="application-settings__label" for="home-transparency" data-settings-text="backdrop"></label>
        <div class="setting-range"><div class="setting-range-controls">
          <input id="home-transparency" type="range" min="0" max="100" step="1" value="100" disabled aria-describedby="home-transparency-description">
          <div class="setting-range-entry"><input class="setting-number" id="home-transparency-number" type="number" min="0" max="100" step="1" value="100" disabled><span aria-hidden="true">%</span></div>
        </div></div>
        <p id="home-transparency-description" class="application-settings__description" data-settings-text="backdropHint"></p>
        <div class="home-backdrop__error" role="status" hidden><span></span>
          <button type="button" data-home-retry data-settings-text="backdropRetry"></button>
        </div>
      </div>
    </div>
    </div>
    <div class="application-settings__panel" data-settings-panel="performance" hidden>
    <div class="application-settings__fields">
    <label class="application-settings__field"><span class="application-settings__label" data-settings-text="pauseWhenFullscreen"></span>
    <select data-performance-setting="fullscreenBehavior" aria-describedby="lens-fullscreen-hint"><option value="pause" data-settings-text="pauseDesktop"></option><option value="ignore" data-settings-text="keepDesktop"></option></select>
    <span id="lens-fullscreen-hint" class="application-settings__description" data-settings-text="fullscreenHint"></span></label>
    <div><div class="application-settings__label" data-settings-text="wallpaperPresets"></div>
    <p class="application-settings__description" data-settings-text="performanceDescription"></p></div>
    ${['focusBehavior','batteryBehavior','powerSaverBehavior','remoteDesktopBehavior'].map((key,index)=>{
      const labels=['pauseWhenFocused','pauseOnBattery','pauseInPowerSaver','pauseInRemoteDesktop'];
      return `<label class="application-settings__field"><span class="application-settings__label" data-settings-text="${labels[index]}"></span><select data-performance-setting="${key}"><option value="pause" data-settings-text="pause"></option><option value="ignore" data-settings-text="ignore"></option></select></label>`;
    }).join('')}
    <div class="application-settings__field"><label class="application-settings__switch-row"><span class="application-settings__label" data-settings-text="resumeAfterLock"></span>
    <input type="checkbox" role="switch" data-performance-setting="restartAfterLockScreen"></label></div>
    <label class="application-settings__field"><span class="application-settings__label" data-settings-text="displayPausePolicy"></span><select data-performance-setting="displayPausePolicy"><option value="per-display" data-settings-text="perDisplay"></option><option value="all" data-settings-text="allDisplays"></option></select></label>
    <label class="application-settings__field"><span class="application-settings__label" data-settings-text="pauseAlgorithm"></span><select data-performance-setting="algorithm"><option value="foreground" data-settings-text="algorithmForeground"></option><option value="all" data-settings-text="algorithmAll"></option><option value="grid" data-settings-text="algorithmGrid"></option></select></label>
    </div></div>
    <div class="application-settings__panel application-settings__diagnostics" data-settings-panel="diagnostics" hidden>
    <div class="application-settings__diagnostics-intro"><div class="application-settings__label" data-settings-text="diagnostics"></div>
    <p class="application-settings__description" data-settings-text="diagnosticDescription"></p>
    <p class="application-settings__privacy" data-settings-text="diagnosticPrivacy"></p></div>
    <div class="application-settings__diagnostics-fields">
    <label class="application-settings__field"><span class="application-settings__label" data-settings-text="diagnosticSummary"></span>
    <textarea data-diagnostic-field="summary" data-settings-placeholder="diagnosticSummaryPlaceholder" rows="4" maxlength="240"></textarea></label></div>
    <div class="application-settings__diagnostics-actions">
    <button type="button" data-diagnostic-action="copy"><span class="application-settings__glyph" aria-hidden="true">&#xE8C8;</span><span data-settings-text="diagnosticCopy"></span></button>
    <button type="button" data-diagnostic-action="export"><span class="application-settings__glyph" aria-hidden="true">&#xE896;</span><span data-settings-text="diagnosticExport"></span></button>
    <button type="button" data-diagnostic-action="clear"><span class="application-settings__glyph" aria-hidden="true">&#xE74D;</span><span data-settings-text="diagnosticClear"></span></button></div>
    <p class="application-settings__diagnostics-events" data-diagnostic-events></p>
    <p class="application-settings__diagnostics-events" data-diagnostic-native></p>
    <p class="application-settings__diagnostics-events" data-diagnostic-mismatches></p>
    <p class="application-settings__diagnostics-events" data-diagnostic-faults></p>
    <div class="application-settings__diagnostics-evidence" data-diagnostic-evidence></div>
    </div>
    </div>
    <p class="application-settings__message" data-settings-message role="status" aria-live="polite"></p></section>`;
  host.replaceChildren(root);
  const $=selector=>root.querySelector(selector),panels=[...root.querySelectorAll('[data-settings-panel]')];
  let state={revision:-1,language:'zh-CN',performanceSettings:{...defaultPerformanceSettings},autostart:true,busy:false,error:''};
  let confirmed={language:'zh-CN',performanceSettings:{...defaultPerformanceSettings},autostart:true,interfaceScale:75};
  let section='general',pending=null,localError='',localNotice='',disposed=false,requested=false,
    displayLanguage='zh-CN',pendingDiagnosticClear=null;
  const scroll=new Map();
  // 脱离文档或 display:none 后浏览器会把 scrollTop 读成 0，不能用它覆盖离开前的位置。
  const captureScroll=()=>{
    if(!root.isConnected || root.hidden)return;
    panels.forEach(panel=>{if(!panel.hidden)scroll.set(panel.dataset.settingsPanel,panel.scrollTop);});
  };
  const effective=key=>pending?.action===key?pending.fields.value:confirmed[key];
  const backdrop=mountHomeBackdrop($('[data-home-backdrop]'),bridge);
  const interfaceScale=mountInterfaceScaleControl($('[data-interface-scale-control]'),{
    onPreview:value=>{
      try{return bridge?.applicationSettings?.('previewInterfaceScale',{value})===true;}catch{return false;}
    },
    onCommit:value=>request('interfaceScale',{value}),
  });
  function syncMifiButton() {
    if(disposed)return;
    const control=$('[data-setting="mifiButton"]'),button=getMifiButton();
    control.checked=button.visible;
    control.setAttribute('aria-checked',String(button.visible));
    syncSettingsControlBusy(control,button.busy);
  }
  function sync() {
    if(disposed) return;
    syncSettingsPending(root,state.revision>=0&&(state.busy||!!pending));
    const language=effective('language'),t=text[language]||text['zh-CN'];
    root.lang=language;root.dataset.settingsSection=section;
    root.querySelector('nav').setAttribute('aria-label',t.categories);
    root.querySelectorAll('[data-settings-text]').forEach(e=>{e.textContent=t[e.dataset.settingsText];});
    backdrop.translate(t);
    root.querySelectorAll('[data-settings-placeholder]').forEach(e=>{e.placeholder=t[e.dataset.settingsPlaceholder];});
    $('[data-settings-heading]').textContent=t[section];
    $('[data-settings-back]').title=t.back;$('[data-settings-back]').setAttribute('aria-label',t.back);
    root.querySelectorAll('button[data-settings-section]').forEach(button=>{
      const selected=button.dataset.settingsSection===section;
      button.setAttribute('aria-label',t[button.dataset.settingsSection]);
      button.title=t[button.dataset.settingsSection];
      button.classList.toggle('active',selected);
      if(selected)button.setAttribute('aria-current','page');else button.removeAttribute('aria-current');
    });
    const busy=state.busy || !!pending || state.revision<0;
    syncMifiButton();
    interfaceScale.sync(effective('interfaceScale'),busy,t.interfaceScaleRatio);
    const dataPath=$('[data-settings-path="data"]');
    dataPath.textContent=dataPath.title=state.dataDirectory || '—';
    const target=state.pendingDataDirectory,folderError=$('[data-directory-error]');
    $('[data-directory-notice]').textContent=target
      ? t.dataFolderPending.replace('{path}',()=>target) : t.dataFolderDescription;
    $('[data-settings-text="dataFolderCancel"]').hidden=!target;
    folderError.hidden=!state.dataDirectoryError;
    folderError.textContent=state.dataDirectoryError ? (t[state.dataDirectoryError] || t.failure) : '';
    syncSettingsControlBusy($('[data-settings-action="chooseDataDirectory"]'),busy);
    for(const key of ['language','autostart']) {
      const control=root.querySelector('[data-setting="'+key+'"]');
      if(key==='language')control.value=effective(key);
      else {control.checked=effective(key);control.setAttribute('aria-checked',String(effective(key)));}
      syncSettingsControlBusy(control,busy);
    }
    const performanceSettings=effective('performanceSettings');
    root.querySelectorAll('[data-performance-setting]').forEach(control=>{
      const key=control.dataset.performanceSetting,value=performanceSettings[key];
      if(control.type==='checkbox') {
        control.checked=value;control.setAttribute('aria-checked',String(value));
      } else control.value=value;
      syncSettingsControlBusy(control,busy);
    });
    const error=localError || state.error,message=$('[data-settings-message]');
    const code=error.toLowerCase().replaceAll('_','-');
    const errorKey=errorKeys[code] || 'failure';
    message.textContent=localNotice || (error?t[errorKey]:state.revision<0?t.loading:'');
    message.hidden=!message.textContent;message.classList.toggle('error',!!error && !localNotice);
    message.setAttribute('role',error?'alert':'status');
    if(displayLanguage!==language) {displayLanguage=language;onLanguage(language);}
    if (diagnostics) {
      const note=diagnostics.note();
      for (const key of ['summary']) {
        const field=$(`[data-diagnostic-field="${key}"]`);
        if (field && doc.activeElement !== field && field.value !== note[key]) field.value=note[key];
      }
      const events=$('[data-diagnostic-events]');
      if (events) events.textContent=t.diagnosticEvents.replace('{count}',String(diagnostics.diagnosticCount?.() ?? diagnostics.list().length));
      const native=diagnostics.native?.() || {};
      const nativeStatus=native.storage==='failed' ? t.diagnosticNativeFailed :
        native.storage==='unavailable' ? (native.available===false ? t.diagnosticNativeUnavailable : t.diagnosticNativeMemory) :
        (native.available===false ? t.diagnosticNativeUnavailable : t.diagnosticNativeReady);
      const nativeLabel=$('[data-diagnostic-native]');
      if (nativeLabel) nativeLabel.textContent=t.diagnosticNative.replace('{status}',nativeStatus);
      const mismatches=diagnostics.mismatches?.() || native.mismatches || [];
      const mismatchLabel=$('[data-diagnostic-mismatches]');
      if (mismatchLabel) mismatchLabel.textContent=mismatches.length
        ? t.diagnosticMismatch.replace('{count}',String(mismatches.length)) : '';
      const faultsLabel=$('[data-diagnostic-faults]');
      if (faultsLabel) faultsLabel.textContent=(native.faults || []).length
        ? t.diagnosticFault.replace('{count}',String(native.faults.length)) : '';
      const evidence=$('[data-diagnostic-evidence]');
      if(evidence) {
        evidence.replaceChildren();
        const componentName=value=>({dock:'Dock',taskbar:language==='en'?'Taskbar':'任务栏',wallpaper:language==='en'?'Wallpaper':'壁纸',
          icons:language==='en'?'Desktop icons':'桌面图标',organizer:language==='en'?'Organizer':'图标收纳',weather:language==='en'?'Weather':'天气',
          calendar:language==='en'?'Calendar':'日历',performance:language==='en'?'Performance':'性能',almanac:language==='en'?'Almanac':'黄历'})[value] || value;
        for(const mismatch of mismatches.slice(0,12)) {
          const row=doc.createElement('p');
          row.className='application-settings__diagnostics-evidence-item';
          const reason=mismatch.reason?t.diagnosticReason.replace('{reason}',mismatch.reason):'';
          row.textContent=t.diagnosticMismatchDetail.replace('{component}',componentName(mismatch.component))
            .replace('{expected}',mismatch.expected).replace('{actual}',mismatch.actual).replace('{reason}',reason);
          evidence.append(row);
        }
        for(const fault of (native.faults||[]).slice(0,12)) {
          const row=doc.createElement('p');
          row.className='application-settings__diagnostics-evidence-item';
          const message=fault.message?t.diagnosticFaultMessage.replace('{message}',fault.message):'';
          const count=fault.count>1?t.diagnosticRepeat.replace('{count}',String(fault.count)):'';
          row.textContent=t.diagnosticFaultDetail.replace('{component}',componentName(fault.component))
            .replace('{code}',fault.code).replace('{message}',message).replace('{count}',count);
          evidence.append(row);
        }
      }
    }
  }
  function render(nextSection) {
    if(disposed) return null;
    if(nextSection!==undefined&&!sections.includes(nextSection))nextSection='general';
    captureScroll();
    if(sections.includes(nextSection))section=nextSection;
    if(root.parentNode!==host)host.replaceChildren(root);
    panels.forEach(panel=>{panel.hidden=panel.dataset.settingsPanel!==section;});
    const panel=$(`[data-settings-panel="${section}"]`);
    panel.scrollTop=scroll.get(section) || 0;
    sync();
    if(section==='diagnostics')try {bridge?.diagnostics?.('snapshot');} catch {}
    return root;
  }
  function request(action,fields={}) {
    if(disposed) return false;
    const snapshot=action==='snapshot';
    // 选择目录由用户直接取消或确认，不进入“保存中”，否则取消后界面会卡在保存态。
    const picking=action==='chooseDataDirectory';
    if(!snapshot && (state.revision<0 || state.busy || pending)) return false;
    if(!snapshot && !picking) {pending={action,fields,revision:state.revision};localError='';sync();}
    let sent=false;
    try {sent=bridge?.applicationSettings?.(action,fields)===true;} catch { /* 不显示宿主异常内容。 */ }
    if(!sent) {if(!snapshot && !picking)pending=null;localError='unavailable';sync();}
    return sent;
  }
  function handleMessage(message) {
    if(disposed) return false;
    if(message?.type==='home-backdrop-state') {backdrop.receive(message);return true;}
    if(message?.type==='diagnostics-state') {
      if(!DIAGNOSTICS_ENABLED)return false;
      diagnostics?.record?.(message);
      sync();
      if(pendingDiagnosticClear!==null&&message.revision>pendingDiagnosticClear) {
        pendingDiagnosticClear=null;
        if(message.storage!=='failed') {
          diagnostics?.clear();diagnostics?.clearNote();diagnostics?.record?.(message);
        }
        setDiagnosticMessage(message.storage==='failed'
          ? text[effective('language')].diagnosticClearFailed
          : text[effective('language')].diagnosticCleared);
      }
      return true;
    }
    if(!validApplicationSettingsState(message))return false;
    if(message.revision<=state.revision)return true;
    const showFolderChange=state.revision>=0 && section==='general' && !root.hidden &&
      ((message.pendingDataDirectory && message.pendingDataDirectory!==state.pendingDataDirectory) ||
       (message.dataDirectoryError && message.dataDirectoryError!==state.dataDirectoryError));
    state={...message};
    // settled 快照始终携带 native 已确认值；回滚失败也必须显示实际值，不能捏造恢复成功。
    if(!message.busy)confirmed={language:message.language,performanceSettings:{...message.performanceSettings},
      autostart:message.autostart,interfaceScale:message.interfaceScale??75};
    if(pending && !message.busy && message.revision>pending.revision)pending=null;
    localError='';sync();
    if(showFolderChange)$('[data-directory-notice]').closest('.application-settings__field').scrollIntoView?.({block:'nearest'});
    return true;
  }
  const onClick=event=>{
    const button=event.target.closest?.('button');
    if(!button || !root.contains(button) || button.closest('[hidden]'))return;
    if(button.hasAttribute('data-settings-back')) {hide();onBack();return;}
    if(button.dataset.settingsSection) {render(button.dataset.settingsSection);return;}
    if(button.dataset.settingsAction && !button.disabled && button.getAttribute('aria-disabled')!=='true')
      request(button.dataset.settingsAction);
    if(DIAGNOSTICS_ENABLED&&button.dataset.diagnosticAction) {
      const note=readDiagnosticNote();
      if(button.dataset.diagnosticAction==='clear') {
        const confirmed=typeof globalThis.confirm==='function' ? globalThis.confirm(text[effective('language')].diagnosticClearConfirm) : true;
        if(confirmed) {
          const nativeWasAvailable=diagnostics?.native?.().available===true;
          if(pendingDiagnosticClear!==null)return;
          const revision=diagnostics?.native?.().revision??0;
          pendingDiagnosticClear=revision;
          let sent=false;
          try { sent=bridge?.diagnostics?.('clear')===true; } catch { /* native diagnostics are optional */ }
          if(!sent && nativeWasAvailable) {
            pendingDiagnosticClear=null;
            setDiagnosticMessage(text[effective('language')].diagnosticClearFailed);return;
          }
          if(!sent) {
            pendingDiagnosticClear=null;
            diagnostics?.clear();diagnostics?.clearNote();
            setDiagnosticMessage(text[effective('language')].diagnosticCleared);
          } else setTimeout(()=>{
            if(!disposed&&pendingDiagnosticClear===revision) {
              pendingDiagnosticClear=null;
              setDiagnosticMessage(text[effective('language')].diagnosticClearFailed);
            }
          },5000);
        }
      } else if(button.dataset.diagnosticAction==='copy') copyDiagnostics(note);
      else if(button.dataset.diagnosticAction==='export') exportDiagnostics(note);
    }
  };
  const readDiagnosticNote=()=>Object.fromEntries(['summary'].map(key=>[
    key,$(`[data-diagnostic-field="${key}"]`)?.value || "",
  ]));
  const setDiagnosticMessage=message=>{
    localError='';localNotice=message;sync();
    setTimeout(()=>{if(localNotice===message){localNotice='';sync();}},3500);
  };
  const reportFor=note=>{
    const context=typeof getDiagnosticsContext==='function'?getDiagnosticsContext():{};
    return diagnostics?.buildReport ? diagnostics.buildReport({
      ...context, note, native: diagnostics.native?.(), mismatches: diagnostics.mismatches?.(),
    }) : null;
  };
  const copyDiagnostics=async note=>{
    const report=reportFor(note);if(!report)return;
    const value=diagnostics.text(report);
    try {
      if (typeof globalThis.navigator?.clipboard?.writeText==='function') await globalThis.navigator.clipboard.writeText(value);
      else {
        const area=doc.createElement('textarea');area.value=value;area.style.position='fixed';area.style.opacity='0';
        doc.body.append(area);area.select();doc.execCommand?.('copy');area.remove();
      }
      diagnostics.saveNote(note);setDiagnosticMessage(text[effective('language')].diagnosticCopied);
    } catch {setDiagnosticMessage(text[effective('language')].failure);}
  };
  const exportDiagnostics=note=>{
    const report=reportFor(note);if(!report)return;
    try {
      const blob=new Blob([diagnostics.text(report)],{type:'application/json'});
      const url=URL.createObjectURL(blob),anchor=doc.createElement('a');
      anchor.href=url;anchor.download=`lumadesk-diagnostic-${new Date().toISOString().replaceAll(':','-')}.json`;
      anchor.click();setTimeout(()=>URL.revokeObjectURL(url),0);
      diagnostics.saveNote(note);setDiagnosticMessage(text[effective('language')].diagnosticExported);
    } catch {setDiagnosticMessage(text[effective('language')].failure);}
  };
  const onChange=event=>{
    const performanceKey=event.target.dataset.performanceSetting;
    if(performanceKey) {
      if(event.target.getAttribute('aria-disabled')==='true') {sync();return;}
      const next={...effective('performanceSettings'),[performanceKey]:event.target.type==='checkbox'?event.target.checked:event.target.value};
      request('performanceSettings',{value:next});return;
    }
    const key=event.target.dataset.setting;
    if(key==='mifiButton') {
      if(!getMifiButton().busy)onMifiButtonChange(event.target.checked);
      syncMifiButton();
      return;
    }
    if(!['language','autostart'].includes(key))return;
    if(event.target.getAttribute('aria-disabled')==='true') {sync();return;}
    const value=key==='language'?event.target.value:event.target.checked;
    if(key==='language' && !['zh-CN','zh-TW','en'].includes(value)) {sync();return;}
    request(key,{value});
  };
  const onInput=event=>{
    if(DIAGNOSTICS_ENABLED&&event.target.dataset.diagnosticField && diagnostics) diagnostics.saveNote(readDiagnosticNote());
  };
  const onScroll=event=>{if(event.target.hasAttribute?.('data-settings-panel'))scroll.set(event.target.dataset.settingsPanel,event.target.scrollTop);};
  function hide() {if(disposed)return;interfaceScale.cancel();backdrop.leave();captureScroll();root.hidden=true;}
  function requestSnapshot() {
    const settingsSent=request('snapshot');
    let diagnosticsSent=true;
    if(DIAGNOSTICS_ENABLED)try { diagnosticsSent=bridge?.diagnostics?.('snapshot') !== false; } catch { diagnosticsSent=false; }
    return settingsSent && diagnosticsSent;
  }
  root.addEventListener('click',onClick);root.addEventListener('change',onChange);root.addEventListener('input',onInput);root.addEventListener('scroll',onScroll,true);
  render();
  return {
    render,handleMessage,hide,requestSnapshot,syncMifiButton,
    show(nextSection='general') {
      if(disposed)return null;
      render(nextSection);root.hidden=false;
      backdrop.request();
      $(`[data-settings-panel="${section}"]`).scrollTop=scroll.get(section) || 0;
      if(!requested)requested=requestSnapshot();
      return root;
    },
    dispose() {
      if(disposed)return;
      interfaceScale.dispose();
      backdrop.dispose();
      disposed=true;root.removeEventListener('click',onClick);root.removeEventListener('change',onChange);
      root.removeEventListener('scroll',onScroll,true);root.removeEventListener('input',onInput);pending=null;scroll.clear();root.remove();
    },
  };
}
