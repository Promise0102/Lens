import {toggle} from './dom.js';
import {t} from './localization.js';
import {settingsRange,syncSettingsRange} from './settings-range.js';
import {syncSettingsControlBusy} from './settings-frame.js';
import {validLyricCommand,validLyricState} from './lyric-overlay-protocol.js';

const defaults={enabled:true,fullscreen:true,online:false,localPlayer:true,fontSize:13,offsetMs:0,source:'waiting'};
const icons={
  preview:'<path d="M6 4.5a1 1 0 0 1 1.5-.9l13 7.5a1 1 0 0 1 0 1.8l-13 7.5a1 1 0 0 1-1.5-.9Z" fill="currentColor" stroke="none"/>',
  reset:'<path d="M3.5 5v5h5M4 10a8.2 8.2 0 1 1 .4 5"/>',
  folder:'<path d="M3 9V6a1 1 0 0 1 1-1h5l2 2h8a1 1 0 0 1 1 1v2M3 10h18l-2 9H5Z"/>',
};
const icon=key=>`<svg width="17" height="17" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">${icons[key]}</svg>`;
const waves=()=>`<svg class="lyric-wave" aria-hidden="true" viewBox="0 0 360 132" preserveAspectRatio="none" fill="none">
  ${Array.from({length:17},(_,i)=>`<path d="M-6 ${25+3*i} C76 ${161-i*5} 108 ${-35+i*3} 181 ${60+i} S298 ${145-i*3} 366 ${22+2*i}" stroke="currentColor" stroke-width=".8" opacity="${.08+i*.011}"/>`).join('')}
</svg>`;
const ranges=()=>[
  ['fontSize',t('歌词字号','Font size'),11,17,' px'],
  ['offsetMs',t('时间校准','Timing offset'),-3000,3000,' ms'],
];
const switches=['enabled','fullscreen','online','localPlayer'];
function option(key,label,hint){
  const id='lyric-hint-'+key;
  return `<div class="lyric-row"><div><strong>${label}</strong><p id="${id}">${hint}</p></div>${toggle(defaults[key],label,'lyric-'+key,true,true,id)}</div>`;
}
function markup(){
  const line=t('歌词随音乐滚动','Lyrics move with your music');
  const next=t('展开查看五行歌词','Expand for five lines');
  return `<header class="lyric-head">
    <h1>${t('滚动歌词','Scrolling lyrics')}</h1>
    <div class="lyric-actions">
      <button type="button" class="lyric-button" data-lyric-command="reset">${icon('reset')}${t('恢复默认','Restore defaults')}</button>
      <button type="button" class="lyric-button lyric-primary" data-lyric-command="preview">${icon('preview')}${t('预览效果','Preview')}</button>
    </div>
  </header>
  <div class="lyric-stage" data-lyric-stage aria-hidden="true">
    ${waves()}${waves()}
    <div class="lyric-capsule">
      <span class="lyric-cover"><svg viewBox="0 0 32 32" fill="none"><ellipse cx="16" cy="16" rx="13" ry="5" transform="rotate(-35 16 16)" stroke="white" stroke-width="1.25"/><circle cx="16" cy="16" r="7" fill="#ffffffd9"/><circle cx="23.5" cy="7" r="2" fill="white"/></svg></span>
      <span class="lyric-window"><span class="lyric-lines"><strong>${line}</strong><strong>${next}</strong><strong>${line}</strong></span></span>
      <span class="lyric-bars"><i></i><i></i><i></i><i></i><i></i></span>
    </div>
    <span class="lyric-caption">${t('收起时显示当前行，展开后最多显示五行滚动歌词。','The compact island shows the current line. Expand it for up to five scrolling lines.')}</span>
  </div>
  <div class="lyric-alert" role="alert" hidden><span></span><button type="button" class="lyric-button" data-lyric-command="snapshot">${t('重试','Retry')}</button></div>
  <section class="lyric-panel">
    ${option('localPlayer',t('识别本机网易云音乐','Detect NetEase Cloud Music'),t('读取网易云正在显示的曲目和播放控件。关闭歌词后仍可显示曲目。关闭此项后仅使用已有的 Windows 媒体会话。','Read the visible track and controls, even with lyrics off. Turn this off to use existing Windows media sessions only.'))}
    ${option('enabled',t('在灵动岛中显示歌词','Show lyrics in Dynamic Island'),t('长句会横向滚动。有逐字时间信息时，歌词会逐字高亮。','Long lines scroll sideways. Word highlighting requires word-level timestamps.'))}
    ${option('fullscreen',t('全屏时保留歌词','Keep lyrics in fullscreen'),t('支持无边框全屏。独占全屏游戏可能遮住灵动岛。','Works in borderless fullscreen. Exclusive fullscreen games may cover the island.'))}
    <div class="lyric-ranges">
      ${ranges().map(([key,label,min,max,unit])=>settingsRange('lyric-'+key,label,defaults[key],min,max,unit,true,'lyricOverlay',key)).join('')}
    </div>
    <p class="lyric-timing">${t('带时间轴的歌词可提前或延后显示。正数提前，负数延后。','For timed lyrics, positive values advance the line and negative values delay it.')}</p>
  </section>
  <section class="lyric-panel lyric-source">
    <div class="lyric-row lyric-local">
      <div><div class="lyric-source-head"><strong>${t('歌词来源','Lyrics source')}</strong><span role="status" data-lyric-source></span></div>
      <p>${t('优先匹配本地文件，例如','Local files take priority. Name them')} <code>${t('歌手 - 歌名.lrc','Artist - Title.lrc')}</code>${t('。','.')}</p>
      <p class="lyric-progress-note" hidden>${t('请让网易云音乐显示曲名和播放进度，或打开能显示当前行的桌面歌词。','Show the song title and playback time in NetEase Cloud Music, or use desktop lyrics with a readable current line.')}</p></div>
      <button type="button" class="lyric-button" data-lyric-command="openFolder">${icon('folder')}${t('打开歌词目录','Open lyrics folder')}</button>
    </div>
    ${option('online',t('网易云在线歌词','NetEase online lyrics'),t('缺少本地 LRC 时，将歌名和歌手发送给网易云匹配歌词。匹配成功后可显示封面，歌词高亮和进度条会采用封面主色。','When local LRC is unavailable, send the title and artist to NetEase to match lyrics. Matching artwork can supply the accent for lyrics and progress.'))}
    <p class="lyric-source-note">${t('适配自 YesPlayMusic 社区的网易云插件，无需登录。','Adapted from the YesPlayMusic community’s NetEase plugin. No sign-in required.')}</p>
  </section>`;
}
function sourceName(source){
  return ({
    off:t('已关闭','Off'),
    waiting:t('等待歌词','Waiting for lyrics'),
    local:t('本地 LRC','Local LRC'),
    live:t('网易云桌面歌词','NetEase desktop lyrics'),
    online:t('网易云在线歌词','NetEase online lyrics'),
    searching:t('正在匹配歌词','Matching lyrics'),
    nomatch:t('未匹配到歌词','No matching lyrics'),
    offline:t('在线歌词暂不可用','Online lyrics unavailable'),
    preview:t('预览中','Previewing'),
    timing:t('等待网易云显示播放进度','Waiting for NetEase playback time'),
  })[source]||'';
}
function explanation(error){
  return ({
    save:t('设置保存失败，请检查数据目录权限。','Could not save these settings. Check the data folder permissions.'),
    island:t('灵动岛未开启。请先在「桌面美化」中开启灵动岛。','Turn on Dynamic Island in Desktop styles first.'),
    folder:t('无法打开歌词目录，请检查文件夹权限。','Could not open the lyrics folder. Check its permissions.'),
    disconnected:t('歌词设置未响应，请重试。','Lyrics settings did not respond. Try again.'),
  })[error]||'';
}

export function mountLyricSettings(root,send) {
  root.innerHTML=markup();
  const stage=root.querySelector('[data-lyric-stage]');
  const status=root.querySelector('.lyric-alert');
  const badge=root.querySelector('[data-lyric-source]');
  const timing=root.querySelector('.lyric-progress-note');
  let confirmed=defaults,pending='',timeout=0,disposed=false,disconnected=false;
  const font=size=>stage.style.setProperty('--lyric-size',size+'px');
  function showSource(source) {
    if(badge.dataset.lyricSource===source)return;
    badge.dataset.lyricSource=source;
    badge.textContent=sourceName(source);
    timing.hidden=source!=='timing';
    stage.classList.toggle('is-preview',source==='preview');
  }
  function sync(values=confirmed,error='') {
    const busy=!!pending;
    disconnected=error==='disconnected';
    for(const key of switches) {
      const button=root.querySelector(`[data-action="lyric-${key}"]`);
      button.setAttribute('aria-checked',String(values[key]));
      button.classList.toggle('checked',values[key]);
      syncSettingsControlBusy(button,busy||disconnected);
    }
    for(const button of root.querySelectorAll('[data-lyric-command]'))
      syncSettingsControlBusy(button,busy||(disconnected&&button.dataset.lyricCommand!=='snapshot'));
    for(const [key,,min,max,unit] of ranges())syncSettingsRange(root,'lyric-'+key,values[key],min,max,unit,busy||disconnected);
    status.hidden=!error;
    status.querySelector('span').textContent=explanation(error);
    root.setAttribute('aria-busy',String(busy));
    showSource(values.source);
    font(values.fontSize);
  }
  function failed() {
    if(disposed)return;
    pending='';clearTimeout(timeout);sync(confirmed,'disconnected');
  }
  function command(action,fields={}) {
    if(disposed||pending||(disconnected&&action!=='snapshot')||!validLyricCommand(action,fields))return;
    const next=action==='set'?{...confirmed,[fields.key]:fields.value}:action==='reset'?defaults:confirmed;
    pending=action;sync(next);
    timeout=setTimeout(failed,4500);
    if(!send(action,fields))failed();
  }
  function set(key,value) {command('set',{key,value});}
  function click(event){
    const button=event.target.closest('button');
    if(!button||pending||button.disabled)return;
    if(button.dataset.lyricCommand)command(button.dataset.lyricCommand);
    else {
      const key=switches.find(it=>button.dataset.action==='lyric-'+it);
      if(key)set(key,!confirmed[key]);
    }
  }
  function input({target}) {
    if(!pending && (target.id==='lyric-fontSize'||target.id==='lyric-fontSize-number') &&
        validLyricCommand('set',{key:'fontSize',value:target.valueAsNumber}))font(target.valueAsNumber);
  }
  function restore({target,key}) {
    if(!pending && target.id==='lyric-fontSize-number' && (!key||key==='Escape'))font(confirmed.fontSize);
  }
  root.addEventListener('click',click);
  root.addEventListener('input',input);
  root.addEventListener('focusout',restore);
  root.addEventListener('keydown',restore);
  sync();
  return {
    load:()=>command('snapshot'),
    set,
    receive(message) {
      if(disposed||!validLyricState(message))return;
      // Older hosts did not expose an online provider. Never infer consent.
      if(!Object.hasOwn(message,'online'))message={...message,online:false};
      if(!Object.hasOwn(message,'localPlayer'))message={...message,localPlayer:message.enabled};
      // Passive host source changes must not cancel an in-progress range edit.
      const onlySource=!pending&&!disconnected&&status.hidden&&!message.error&&
        [...switches,'fontSize','offsetMs'].every(key=>confirmed[key]===message[key]);
      clearTimeout(timeout);pending='';confirmed=message;
      if(onlySource)showSource(message.source);else sync(confirmed,message.error);
    },
    dispose() {
      disposed=true;clearTimeout(timeout);
      root.removeEventListener('click',click);
      root.removeEventListener('input',input);
      root.removeEventListener('focusout',restore);
      root.removeEventListener('keydown',restore);
    }
  };
}
