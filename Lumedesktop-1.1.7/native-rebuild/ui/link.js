import {t} from './localization.js';
import {toggle,titlebarBackIcon,escapeHTML as h} from './dom.js';

const symbols={
  change:'<path d="m14 5 5 5M4 20l5-1L21 7a2 2 0 0 0 0-3l-1-1a2 2 0 0 0-3 0L5 15zM12 20h9"/>',
  book:'<path d="M12 6v15M12 6q-4-4-10-2v15q6-2 10 2 4-4 10-2V4q-6-2-10 2Z"/>',
  down:'<path d="m6 9 6 6 6-6"/>',
  bell:'<path d="M5 10a7 7 0 0 1 14 0v3l2 3v1H3v-1l2-3zM9.5 20a3 3 0 0 0 5 0M12 3V1.6"/>',
  scan:'<path d="M3 8V4a1 1 0 0 1 1-1h4m8 0h4a1 1 0 0 1 1 1v4M3 16v4a1 1 0 0 0 1 1h4m8 0h4a1 1 0 0 0 1-1v-4M2 12h20"/>',
  codex:'<path d="m7 7-5 5 5 5m10-10 5 5-5 5M14 4l-4 16"/>',
  halt:'<rect x="5" y="5" width="14" height="14" rx="3"/>',
  file:'<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Z"/><path d="M14 2v6h6M8 12h8m-8 4h5"/>',
  folder:'<path d="M3 8V5a2 2 0 0 1 2-2h5l2.5 3H19a2 2 0 0 1 2 2v1M2 9h20l-2 10a2 2 0 0 1-2 1.5H6A2 2 0 0 1 4 19Z"/>',
  clip:'<rect x="8" y="2" width="8" height="5" rx="2"/><path d="M8 4.5H6a2.5 2.5 0 0 0-2.5 2.5v12.5A2.5 2.5 0 0 0 6 22h12a2.5 2.5 0 0 0 2.5-2.5V7A2.5 2.5 0 0 0 18 4.5H16M8 12h8m-8 4h6"/>',
  copy:'<rect x="8" y="8" width="13" height="13" rx="2.5"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>',
  refresh:'<path d="M4 9a8.4 8.4 0 0 1 14.5-2.2L21 10m0-6v6h-6M20 15a8.4 8.4 0 0 1-14.5 2.2L3 14m0 6v-6h6"/>',
  network:'<rect x="9" y="2" width="6" height="6" rx="1.5"/><rect x="2" y="16" width="6" height="6" rx="1.5"/><rect x="16" y="16" width="6" height="6" rx="1.5"/><path d="M12 8v4M5 16v-4h14M19 12v4"/>',
  check:'<path d="m5 12 4.5 4.5L19 7"/>',
  globe:'<circle cx="12" cy="12" r="9"/><ellipse cx="12" cy="12" rx="4.2" ry="9"/><path d="M3 12h18"/>',
  phone:'<rect x="5.5" y="2" width="13" height="20" rx="3"/><path d="M10.5 18.8h3M10 5h4"/>',
  info:'<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 7v.5"/>',
};
const icon=(key,size=17)=>`<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${symbols[key]}</svg>`;
const tile=key=>`<span class="ln-icon ln-${key}">${icon(key,21)}</span>`;
const btn=(cmd,title,glyph='',variant='')=>`<button type="button" class="ln-btn ${variant}" data-ln="${cmd}">${glyph?icon(glyph):''}${h(title)}</button>`;
// The diagram depicts the desktop service switch alone, not a live peer.
function diagram(){
  return `<svg class="ln-diagram" aria-hidden="true" viewBox="0 0 296 124" fill="none">
    <defs>
      <linearGradient id="ln-screen" x1="0" y1="0" x2="1" y2="1">
        <stop stop-color="#68cbff"/><stop offset=".5" stop-color="#647bff"/><stop offset="1" stop-color="#9671ed"/>
      </linearGradient>
      <linearGradient id="ln-rim" x1="0" y1="0" x2=".3" y2="1">
        <stop stop-color="#ddecff"/><stop offset="1" stop-color="#818eaa"/>
      </linearGradient>
      <linearGradient id="ln-glow" x1="0" y1=".3" x2=".9" y2="1">
        <stop stop-color="#4a61de" stop-opacity=".95"/><stop offset="1" stop-color="#cbc1ff" stop-opacity=".25"/>
      </linearGradient>
      <clipPath id="ln-panel"><rect x="17" y="23" width="109" height="64" rx="4"/><rect x="230" y="16" width="46" height="91" rx="8"/></clipPath>
    </defs>
    <path d="M62 90h19l2.5 14H59.5Z" fill="url(#ln-rim)"/>
    <rect x="48" y="104" width="47" height="3.5" rx="1.75" fill="url(#ln-rim)"/>
    <rect x="12" y="18" width="119" height="74" rx="8" fill="#1e2543" stroke="url(#ln-rim)" stroke-width="2"/>
    <rect x="226" y="12" width="54" height="99" rx="12" fill="#1e2543" stroke="url(#ln-rim)" stroke-width="2"/>
    <g clip-path="url(#ln-panel)">
      <path d="M10 11h270v100H10z" fill="url(#ln-screen)"/>
      <path d="M12 67Q65 79 83 50T148 9L137 111H4Z" fill="url(#ln-glow)"/>
      <path d="M3 78C74 113 96 14 147 32V97H2Z" fill="#344fc2" opacity=".46"/>
      <path d="M205 54Q256 69 287 15V122H220Z" fill="#a4b5ff" opacity=".53"/>
      <path d="M215 75C253 84 260 47 288 53V128H215Z" fill="#4948cd" opacity=".69"/>
    </g>
    <rect x="246" y="18.5" width="14" height="3" rx="1.5" fill="#182338"/>
    <rect x="244" y="102" width="18" height="2" rx="1" fill="#ffe" opacity=".85"/>
    <path d="M141 61h74" stroke="currentColor" opacity=".55" stroke-width="2" stroke-linecap="round" stroke-dasharray="1 6"/>
    <circle cx="178" cy="61" r="18" fill="currentColor" fill-opacity=".12"/>
    <circle cx="178" cy="61" r="15" class="ln-center"/>
    <path d="M170 57h15l-4-4m4 12h-15l4 4" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.9"/>
  </svg>`;
}
function errorText(code){
  return {
    missing:t('找不到风传组件，请重新安装完整的 Lens。','The WindSend component is missing. Reinstall the complete Lens package.'),
    integrity:t('风传组件未通过校验，请从原安装包恢复。','WindSend could not be verified. Restore it from the original installation package.'),
    running:t('检测到其他风传进程或同名启动项，请先在原风传中关闭开机自启并退出。','Another copy of WindSend or its startup entry was found. Turn off its launch at startup and quit it.'),
    busy:t('传输端口已被占用，请关闭占用端口的程序后重试。','The transfer port is in use. Close the app using it and try again.'),
    start:t('风传启动失败，请检查安装文件后重试。','WindSend could not start. Check the installation and try again.'),
    stopped:t('风传已退出，可重新打开互联。','WindSend exited. Turn Link on to start it again.'),
    folder:t('无法打开安卓安装包目录，请检查安装文件。','Could not open the Android installer folder. Check the installation.'),
    receiveConfig:t('无法读取或保存接收文件夹，请选择可写入的本地文件夹后重试。','Could not open or save the receive folder. Try a writable local folder.'),
    offline:t('暂时无法获取互联状态。','Could not read Link status.'),
  }[code]||'';
}
function markup(){
  return `<link rel="stylesheet" href="link.css">
    <div class="settings-side-nav"><button type="button" class="settings-side-nav__back settings-side-nav__back--titlebar" data-action="back" aria-label="${t('返回桌面美化','Back to desktop styles')}">${titlebarBackIcon}</button></div>
    <div class="ln-scroll"><div class="ln-inner" aria-busy="true">
      <header class="ln-heading ln-flex">
        <h1>${t('互联','Link')}</h1>
        ${btn('openApk',t('打开安卓安装包目录','Open Android installer folder'),'folder')}
      </header>
      <section class="ln-card ln-service" data-live="false">
        ${diagram()}
        <div class="ln-body">
          <div class="ln-flex"><h2>${t('风传','WindSend')}</h2><span class="ln-status" role="status"></span></div>
          <p data-ln-hint></p>
          <ul class="ln-phones" aria-label="${t('定向投送设备','Direct transfer devices')}" aria-live="polite" hidden></ul>
        </div>
        <div class="ln-switch ln-flex"><strong>${t('启用互联','Enable Link')}</strong>
          ${toggle(false,t('启用互联','Enable Link'),'link-toggle',true)}</div>
      </section>
      <div class="ln-alert ln-flex" role="status" hidden><span class="ln-body"></span>${btn('snapshot',t('重试','Retry'))}</div>
      <section class="ln-card ln-alerts" aria-labelledby="ln-alert-title">
        <header class="ln-flex ln-alert-top">
          ${tile('bell')}<h2 id="ln-alert-title">${t('手机提醒','Phone alerts')}</h2>
          <p>${t('手机需开启「后台互联」并允许通知。提醒会发给所有在线的已配对手机。','Turn on Background Link and notifications on your phone. Alerts go to all paired phones currently online.')}</p>
        </header>
        <div class="ln-alert-grid">
          <div class="ln-progress">
            <div class="ln-flex ln-alert-label">
              <strong class="ln-body">${t('进度完成提醒','Progress alerts')}</strong>
              ${btn('scanProgress',t('扫描进度条','Find progress bars'),'scan','ln-subtle ln-scan')}
              ${btn('stopProgress',t('停止监测','Stop watching'),'halt','ln-subtle ln-stop')}
            </div>
            <p class="ln-progress-status" role="status" aria-live="polite"></p>
            <div class="ln-progress-list" hidden></div>
          </div>
          <div class="ln-codex-panel">
            <div class="ln-flex ln-alert-label">
              <strong class="ln-flex ln-body">${icon('codex',19)}${t('Codex 提醒','Codex alerts')}</strong>
              <div class="ln-switch ln-flex">${toggle(false,t('Codex 提醒','Codex alerts'),'link-codex',true,false,'ln-codex-help')}</div>
            </div>
            <p id="ln-codex-help">${t('完成任务或需要你选择时提醒。可能包含对话名称、问题和选项。只转发开启后的新事件，错过的提醒不补发。','Get alerts when a task finishes or needs a choice. They may include the conversation title, question and options. Only new events are sent. Missed alerts are never replayed.')}</p>
          </div>
        </div>
      </section>
      <div class="ln-columns">
        <section class="ln-card ln-receive" aria-labelledby="ln-receive-title">
          <header class="ln-flex">${tile('folder')}<h2 class="ln-body" id="ln-receive-title">${t('接收文件夹','Receive folder')}</h2></header>
          <p class="ln-receive-note">${t('手机发来的文件将保存到这里。','Files sent from your phone are saved here.')}</p>
          <div class="ln-path" dir="ltr" tabindex="0" aria-label="${t('接收路径','Folder path')}"></div>
          <div class="ln-folder-actions ln-flex">
            ${btn('openReceiveFolder',t('打开文件夹','Open folder'),'folder','ln-primary')}
            ${btn('chooseReceiveFolder',t('更改位置','Change location'),'change')}
          </div>
          <div class="ln-folder-status" role="status" hidden></div>
          <div class="ln-pending ln-flex" hidden>
            <p class="ln-body">${t('重启互联后，新文件将保存到所选位置。','New files will use this location after you restart Link.')}</p>
            ${btn('restartLink',t('重启互联','Restart Link'),'refresh','ln-subtle')}
          </div>
        </section>
        <section class="ln-card ln-network">
          <header class="ln-flex">${tile('network')}<h2 class="ln-body">${t('本机地址','PC addresses')}</h2>
            ${btn('refresh',t('刷新','Refresh'),'refresh','ln-subtle')}</header>
          <div class="ln-addresses"></div>
          <div class="ln-port ln-flex"><span>${t('端口','Port')}</span><b></b><span class="ln-copy-status" role="status"></span></div>
          <div class="ln-channel ln-flex"><span class="ln-body">${t('灵动岛投送','Island transfers')}</span><span data-ln-channel role="status"></span></div>
        </section>
      </div>
      <details class="ln-guide">
        <summary class="ln-flex">${tile('book')}<span>${t('使用指南','How to use Link')}</span><span class="ln-guide-label ln-body">${t('配对、文件互传与剪贴板','Pairing, file transfers and clipboard')}</span>${icon('down',18)}</summary>
        <div class="ln-columns ln-guide-content">
        <section class="ln-card ln-pair">
          <header class="ln-flex">${tile('phone')}<h2>${t('首次配对','Pair your phone')}</h2></header>
          <ol>
            <li><strong>${t('安装手机端','Install WindSend on Android')}</strong>
              <p>${t('将安卓安装包传到手机并安装。手机和电脑先连到同一可信网络。','Transfer the APK to your phone and install it. Start on the same trusted network as your PC.')}</p></li>
            <li><strong>${t('电脑开启快速配对','Enable quick pairing on the PC')}</strong>
              <p>${t('开启互联，右键点击 Windows 托盘中的风传图标，选择「快速配对」。','Turn on Link. Right-click WindSend in the Windows system tray and choose Quick pairing.')}</p></li>
            <li><strong>${t('在手机上添加电脑','Add this PC on your phone')}</strong>
              <p>${t('点「＋」选择「自动发现」，或选「指定地址」填写电脑 IP 和端口。','In WindSend, tap + and use Auto discovery. To connect by address, enter this PC’s IP address and port.')}</p></li>
          </ol>
          <p class="ln-island" data-link-pair-extra>${icon('info',16)}<span>${t('请安装随 Lens 提供的最新版手机端。配对后打开手机端即可连接灵动岛。要在锁屏或切换应用后保持连接，请在「连续剪贴板同步」页开启「后台互联」。','Install the latest Android app bundled with Lens. After pairing, open it to join Dynamic Island. For a persistent connection, turn on Background Link under Live clipboard sync.')}</span></p>
        </section>
        <div class="ln-guide-stack">
        <section class="ln-card ln-usage">
          <header class="ln-flex">${tile('file')}<h2>${t('文件互传','File transfer')}</h2></header>
          <p>${t('电脑复制文件或文件夹后，在手机端点「复制」接收。手机发到电脑时，点「文件」选择要发送的文件。','Copy files or folders on your PC, then tap Copy on your phone to receive them. To send to your PC, tap File and choose files on your phone.')}</p>
        </section>
        <section class="ln-card ln-usage">
          <header class="ln-flex">${tile('clip')}<h2>${t('共享剪贴板','Shared clipboard')}</h2></header>
          <p>${t('在手机端点「复制」获取电脑剪贴板，点「推送」把手机剪贴板发到电脑。需要持续同步时，在手机的设备菜单开启「连续剪贴板同步」。','On your phone, tap Copy to get the PC clipboard or Push to send the phone clipboard. For continuous sync, open the phone’s device menu and enable live clipboard sync.')}</p>
        </section>
        </div>
        </div>
          <div class="ln-remote"><strong class="ln-flex">${icon('globe',16)}${t('跨网络连接','Across networks')}</strong>
            <p>${t('两端加入同一个 Tailscale 私网，在手机上填写电脑的 Tailscale IP。灵动岛发送和手机提醒需要直连，风传中继仅用于常规互传与剪贴板。','Join the same Tailscale network and enter the PC’s Tailscale IP on the phone. Dynamic Island and phone alerts need a direct connection. WindSend Relay supports regular transfers and clipboard sync.')}</p></div>
      </details>
    </div></div>`;
}
export function confirmStop(app,restart=false){
  // WebView disables script dialogs. An accessible, in-app confirmation is
  // shared by both entry points, including the home card's master switch.
  return new Promise(resolve=>{
    const d=app.ownerDocument.createElement('dialog');
    d.className='ln-confirm';
    d.setAttribute('aria-labelledby','ln-confirm-title');
    d.setAttribute('aria-describedby','ln-confirm-body');
    d.innerHTML=`<link rel="stylesheet" href="link.css">
      <h2 id="ln-confirm-title">${restart?t('重启互联？','Restart Link?'):t('关闭互联？','Turn off Link?')}</h2>
      <p id="ln-confirm-body">${restart
        ?t('重启会中断正在传输的文件，并暂时暂停剪贴板同步和手机提醒。确认传输已完成后再继续。','Restarting interrupts file transfers and briefly pauses clipboard sync and alerts. Make sure transfers are complete before continuing.')
        :t('风传将退出，文件传输、剪贴板同步和手机提醒将停止。','WindSend will quit. File transfers, clipboard sync and phone alerts will stop.')}</p>
      <div class="ln-flex">${btn('cancel',t('取消','Cancel'))}${btn('stop',restart?t('重启互联','Restart Link'):t('关闭互联','Turn off Link'),'','ln-danger')}</div>`;
    d.querySelector('[data-ln="cancel"]').autofocus=true;
    d.addEventListener('click',event=>{
      const target=event.target.closest('[data-ln]');
      if(target)d.close(target.dataset.ln);
    });
    d.addEventListener('close',()=>{d.remove();resolve(d.returnValue==='stop');},{once:true});
    app.appendChild(d);
    try{d.showModal();}catch{d.remove();resolve(false);}
  });
}
export function mountLink(root,send) {
  root.innerHTML=markup();
  const el=s=>root.querySelector(s),card=el('.ln-service'),state=el('.ln-status'),hint=el('[data-ln-hint]');
  const onOff=el('[data-action="link-toggle"]'),inner=el('.ln-inner'),list=el('.ln-addresses');
  const alert=el('.ln-alert'),feedback=el('.ln-copy-status');
  const progress=el('.ln-progress-list'),summary=el('.ln-progress-status'),alerts=el('.ln-alerts');
  const scan=el('[data-ln="scanProgress"]'),stop=el('[data-ln="stopProgress"]'),codex=el('[data-action="link-codex"]');
  const phones=el('.ln-phones'),channel=el('[data-ln-channel]'),directory=el('.ln-path');
  const openFolder=el('[data-ln="openReceiveFolder"]'),changeFolder=el('[data-ln="chooseReceiveFolder"]');
  const pending=el('.ln-pending'),folderStatus=el('.ln-folder-status');
  // Native snapshots drive progress. No timers, polling, activity titles,
  // clipboard content or Codex event payloads are stored on this page.
  const meters=new Map();
  function syncAlerts(data,action) {
    const live=!!data?.enabled&&data?.error!=='offline';
    const mode=live?data.progressStatus:'';
    const scanning=mode==='scanning'||action==='scanProgress',watching=mode==='watching';
    const items=live&&!scanning?data.progress??[]:[];
    const rows=watching?items.filter(item=>item.id===data.watching):items;
    alerts.dataset.mode=scanning?'scanning':mode;
    scan.hidden=watching||scanning;
    stop.hidden=!watching&&!scanning;
    scan.disabled=stop.disabled=codex.disabled=!!action||!live;
    const enabled=live&&data.codex===true;
    codex.setAttribute('aria-checked',String(enabled));
    codex.classList.toggle('checked',enabled);
    const description=!live?t('请先启用互联。','Turn on Link to use phone alerts.'):
      scanning?t('正在查找可读取进度的应用…','Looking for accessible progress bars…'):
      watching?t('正在监测，进度达到 100% 时通知手机。','Watching this task. Your phone will be notified at 100%.'):
      mode==='done'?t('进度已完成。可选择下一项或重新扫描。','Completed. Choose another task or scan again.'):
      mode==='lost'?t('进度条已消失，监测已停止。可重新扫描。','Progress bar disappeared. Watching stopped. Scan again to retry.'):
      mode==='unsupported'?t('未找到可读取的进度条。请在应用显示进度时重试。','No supported progress bars found. Try again while progress is visible.'):
      items.length?t('选择一项监测，完成时通知手机。','Pick a task to get an alert when it finishes.'):
        t('扫描当前应用的进度条，选择一项在完成时提醒。','Find progress bars and pick one to watch until it finishes.');
    if(summary.textContent!==description)summary.textContent=description;
    // Keep focus and scroll position while native updates change only a percentage.
    const present=new Set(rows.map(item=>item.id));
    for(const [id,obj] of meters)if(!present.has(id)){obj.row.remove();meters.delete(id);}
    for(const item of rows){
      let obj=meters.get(item.id);
      if(!obj){
        const row=root.ownerDocument.createElement('div');row.className='ln-task ln-flex';
        row.innerHTML='<div class="ln-body"><div class="ln-flex"><bdi></bdi><span></span></div><progress max="100"></progress></div><button type="button" class="ln-btn ln-subtle" data-ln="watchProgress"></button>';
        const button=row.querySelector('button');
        button.dataset.task=item.id;
        obj={row,name:row.querySelector('bdi'),percent:row.querySelector('span'),meter:row.querySelector('progress'),button};
        meters.set(item.id,obj);progress.append(row);
      }
      const {row,name,percent,meter,button}=obj;
      const done=item.percent===100;
      row.classList.toggle('ln-complete',done);
      if(name.textContent!==item.name){
        name.textContent=item.name;name.title=item.name;
        meter.setAttribute('aria-label',item.name);
        button.setAttribute('aria-label',t('监测 ','Watch ')+item.name);
      }
      if(!meter.hasAttribute('value')||meter.value!==item.percent){
        meter.value=item.percent;percent.textContent=String(item.percent)+'%';
      }
      button.textContent=t('监测','Watch');
      button.disabled=!!action||!live||done||watching;
      button.hidden=done||watching;
    }
    progress.hidden=rows.length===0;
  }
  let last=null,disposed=false,copyEpoch=0,feedbackTimer=0,signature='';
  function addressRows(rows){
    const key=JSON.stringify([last?.enabled,rows]);
    if(key===signature)return;
    signature=key;
    ++copyEpoch;
    feedback.textContent='';
    list.replaceChildren();
    if(!rows.length){
      const p=root.ownerDocument.createElement('p');
      p.textContent=last?.enabled?t('未检测到私网地址。连接网络后请刷新。','No private network address found. Connect to a network and refresh.')
        :t('开启互联或点击「刷新」查看本机地址。','Turn on Link or refresh to see this PC’s addresses.');
      list.append(p);return;
    }
    for(const {ip,name} of rows){
      const row=root.ownerDocument.createElement('div');
      row.className='ln-address ln-flex';
      row.innerHTML=`<span class="ln-body"></span><code dir="ltr" tabindex="0"></code>${btn('copy',t('复制','Copy'),'copy','ln-copy')}`;
      row.firstElementChild.textContent=name||t('网络适配器','Network adapter');
      row.firstElementChild.title=name;
      row.querySelector('code').textContent=ip;
      row.querySelector('button').setAttribute('aria-label',t('复制地址 ','Copy address ')+ip);
      list.append(row);
    }
  }
  // One explicit click, only the displayed IP, no clipboard read or watchers.
  async function copy(button){
    const epoch=++copyEpoch,code=button.parentElement.querySelector('code');
    const ip=code.textContent;
    if(!last?.addresses?.some(n=>n.ip===ip))return;
    clearTimeout(feedbackTimer);
    feedback.textContent='';
    try{
      await root.ownerDocument.defaultView.navigator.clipboard.writeText(ip);
      if(disposed||epoch!==copyEpoch)return;
      feedback.textContent=t('已复制 ','Copied ')+ip;
      feedbackTimer=setTimeout(()=>{feedback.textContent='';},2300);
    }catch{
      if(disposed||epoch!==copyEpoch)return;
      const selection=root.ownerDocument.getSelection();
      selection?.selectAllChildren(code);
      feedback.textContent=t('请按 Ctrl+C 手动复制','Press Ctrl+C to copy');
    }
  }
  let phoneSignature='',confirmingRestart=false;
  function syncPhones(data){
    const unavailable=data?.error==='offline';
    const enabled=!!data?.enabled&&!unavailable;
    const mode=enabled?data.channel:'off';
    const rows=data?.phones??[];
    const registered=rows.length>0;
    const online=mode==='ready'&&rows.some(phone=>phone.online);
    const status=unavailable?t('状态未知','Unknown'):
      mode==='ready'?(online?t('可发送','Ready to send'):t('等待手机','Waiting for phone')):
      mode==='starting'?t('正在连接','Connecting'):
      mode==='unavailable'?t('暂不可用','Unavailable'):
      enabled?t('未就绪','Not ready'):t('未启用','Off');
    const message=unavailable?t('请重试以读取互联状态。','Retry to check Link status.'):
      !enabled?t('开启后，风传将在 Windows 托盘运行。','Turn on Link to run WindSend in the system tray.'):
      mode==='unavailable'?t('灵动岛投送暂不可用。请检查端口 6780 后刷新。','Island transfers are unavailable. Check port 6780 and refresh.'):
      mode==='starting'?t('正在连接手机投送服务…','Connecting to the phone transfer service…'):
      mode!=='ready'?t('请从风传托盘菜单配对手机。','Pair a phone from the WindSend tray menu.'):
      online?t('将文件拖到灵动岛，选择在线手机即可发送。','Drag files to Dynamic Island and select an online phone.'):
      registered?t('请在手机上打开棱光互联，或开启「后台互联」保持在线。','Open the Android app or enable Background Link to stay online.'):
      t('已在风传配对？请打开随 Lens 提供的最新版棱光互联。','Already paired in WindSend? Open the latest Android app bundled with Lens.');
    if(hint.textContent!==message)hint.textContent=message;
    if(channel.textContent!==status)channel.textContent=status;
    channel.dataset.level=online?'live':mode==='unavailable'?'warn':'idle';
    const key=JSON.stringify([mode,rows]);
    if(key===phoneSignature)return;
    phoneSignature=key;
    phones.replaceChildren();
    phones.hidden=!registered;
    for(const phone of rows){
      const ready=mode==='ready'&&phone.online;
      const li=root.ownerDocument.createElement('li');li.className='ln-phone-chip';
      li.dataset.online=String(ready);
      li.innerHTML=`${icon('phone',16)}<bdi></bdi><span></span>`;
      const label=li.querySelector('bdi');
      label.textContent=phone.name;label.title=phone.name;
      li.querySelector('span').textContent=ready?t('在线','Online'):t('离线','Offline');
      phones.append(li);
    }
  }
  function syncFolder(data,action){
    const supported=typeof data?.receiveFolder==='string';
    const path=data?.receiveFolder||'';
    const value=path||(!data?t('正在读取…','Checking…'):supported?t('暂未读取到接收位置','Receive location not available yet'):t('暂不可用','Unavailable'));
    if(directory.textContent!==value){directory.textContent=value;directory.title=path;}
    directory.dataset.empty=String(!path);
    const inactive=!!action||!supported||data?.error==='offline';
    changeFolder.disabled=inactive;
    openFolder.disabled=inactive||!path;
    pending.hidden=!(data?.enabled&&data.receivePending&&supported);
    const detail=data?.error==='receiveConfig'?errorText(data.error):
      action==='chooseReceiveFolder'?t('请在系统窗口中选择文件夹…','Choose a folder in the system dialog…'):
      action==='restartLink'?t('正在重启互联…','Restarting Link…'):'';
    if(folderStatus.textContent!==detail)folderStatus.textContent=detail;
    folderStatus.hidden=!detail;
    folderStatus.classList.toggle('ln-warning',data?.error==='receiveConfig');
  }
  async function restart(){
    if(confirmingRestart||!last?.enabled||!last.receivePending)return;
    confirmingRestart=true;
    const desired=last.receiveFolder;
    try{
      if(await confirmStop(root,true)&&!disposed&&last?.enabled&&last.receivePending&&last.receiveFolder===desired)
        send('restartLink');
    }finally{confirmingRestart=false;}
  }
  function sync(data,action=''){
    last=data;
    const live=!!data?.enabled,offline=data?.error==='offline',loading=!!action;
    inner.setAttribute('aria-busy',String(loading));
    card.dataset.live=String(live&&!offline);
    state.textContent=action==='enable'?t('正在启动','Starting'):action==='disable'?t('正在停止','Stopping'):
      action==='restartLink'?t('正在重启','Restarting'):
      action==='snapshot'&&!data?t('正在读取','Checking'):
      offline?t('状态未知','Unknown'):live?t('已启动','Running'):t('未启动','Stopped');
    syncPhones(data);
    onOff.setAttribute('aria-checked',String(live));
    onOff.classList.toggle('checked',live);
    onOff.disabled=loading||offline;
    const error=data?.error==='receiveConfig'?'':errorText(data?.error);
    alert.hidden=!error;
    alert.firstElementChild.textContent=error;
    alert.querySelector('button').hidden=!offline;
    if(!action){
      addressRows(data?.addresses??[]);
      el('.ln-port b').textContent=String(data?.port||'—');
    }
    for(const btn of root.querySelectorAll('button[data-ln]'))
      btn.disabled=loading||(offline&&btn.dataset.ln!=='snapshot');
    syncFolder(data,action);
    syncAlerts(data,action);
  }
  function click(event){
    const btn=event.target.closest('button[data-ln],[data-action="link-codex"]');
    if(!btn||btn.disabled||disposed)return;
    if(btn===codex){
      if(last?.enabled)send('codex',{value:!last.codex});
      return;
    }
    const action=btn.dataset.ln;
    if(action==='copy')copy(btn);
    else if(action==='watchProgress'&&last?.enabled&&last.progress?.some(row=>row.id===btn.dataset.task&&row.percent<100)){
      send(action,{value:btn.dataset.task});
    }
    else if((action==='scanProgress'||action==='stopProgress')&&last?.enabled)send(action);
    else if(action==='restartLink')restart();
    else if(['refresh','openApk','snapshot','openReceiveFolder','chooseReceiveFolder'].includes(action))send(action);
  }
  root.addEventListener('click',click);
  sync(null,'snapshot');
  return {
    sync,busy:action=>sync(last,action),offline:()=>sync({enabled:false,error:'offline'}),
    dispose(){
      disposed=true;++copyEpoch;last=null;signature=phoneSignature='';meters.clear();
      root.querySelector('dialog.ln-confirm')?.close('cancel');
      clearTimeout(feedbackTimer);root.removeEventListener('click',click);
    },
  };
}
