import {t} from './localization.js';
import {toggle,titlebarBackIcon} from './dom.js';

const art={
  search:'<circle cx="10.5" cy="10.5" r="7.5"/><path d="m16 16 5.3 5.3"/>',
  quickSettings:'<path d="M3 7h4m5 0h9M3 17h9m5 0h4"/><circle cx="9.5" cy="7" r="2.5"/><circle cx="14.5" cy="17" r="2.5"/>',
  check:'<path d="m4 12 5.2 5.2L20 6"/>',
  zen:'<path d="m12 2 2.4 7.6L22 12l-7.6 2.4L12 22l-2.4-7.6L2 12l7.6-2.4Z"/>',
  start:'<path fill="currentColor" stroke="none" d="M3 3h8.2v8.2H3zm9.8 0H21v8.2h-8.2zM3 12.8h8.2V21H3zm9.8 0H21V21h-8.2z"/>',
  explorer:'<path d="M2.8 7.5V5.8c0-1 .7-1.8 1.7-1.8H10l2.2 2.3h7.3q1.7 0 1.7 1.7v10.2q0 1.8-1.8 1.8H4.6q-1.8 0-1.8-1.8zM3 10h18"/>',
  notifications:'<path d="M5.5 10a6.5 6.5 0 1 1 13 0c0 4.5 2.2 5.2 2.2 6.8 0 .9-.7 1.2-1.8 1.2H5.1c-1.1 0-1.8-.3-1.8-1.2 0-1.6 2.2-2.3 2.2-6.8ZM10 21q2 1.4 4 0M12 2v1.5"/>',
  settings:'<path d="M10 2h4l.6 2.7 2 .9 2.4-1.2 2.2 3.5-2 2 .3 2.1-.3 2.1 2 2-2.2 3.5-2.4-1.2-2 .9L14 22h-4l-.6-2.7-2-.9L5 19.6l-2.2-3.5 2-2-.3-2.1.3-2.1-2-2L5 4.4l2.4 1.2 2-.9Z"/><circle cx="12" cy="12" r="3.3"/>',
  refresh:'<path d="M4 9a8.4 8.4 0 0 1 14.5-2.2L21 10m0-6v6h-6M20 15a8.4 8.4 0 0 1-14.5 2.2L3 14m0 6v-6h6"/>',
  reset:'<path d="M3.5 5v5h5M4 10a8.2 8.2 0 1 1 .4 5"/>',
};
const icon=(name,size=17)=>`<svg aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">${art[name]}</svg>`;
const targets=()=>[
  ['explorer',2,t('文件资源管理器','File Explorer')],
  ['start',1,t('开始菜单','Start menu')],
  ['search',16,t('搜索','Search')],
  ['settings',8,t('Windows 设置','Windows Settings')],
  ['notifications',4,t('通知中心','Notification Center')],
  ['quickSettings',32,t('快速设置','Quick Settings')],
];
const materials=()=>[
  [2,t('云母','Mica'),t('使用壁纸色调，背景柔和稳定。','Tints the window with the colours of your wallpaper.')],
  [3,t('亚克力','Acrylic'),t('模糊窗口后方的内容，保留背景色彩。','Softens the colours of the windows behind it.')],
  [4,t('选项卡云母','Mica Alt'),t('加深标题栏与内容区的色彩层次。','Adds contrast between the title bar and content.')]
];
const panelStyles=()=>[
  ['zen',t('原版','Original'),t('采用 ZenDesktop 原版预设，各面板使用不同的模糊和亮度。','Each panel uses the blur and brightness from the original ZenDesktop preset.')],
  ['liquid',t('液态玻璃','Liquid glass'),t('柔和的折射和边缘高光，保留背景层次。','Soft refraction and highlights separate the surface from the background.')],
  ['clear',t('清透','Clear'),t('让背景更加清晰，减少面板遮挡。','Shows more of the background through each panel.')],
  ['soft',t('磨砂','Frosted'),t('柔化背景细节，方便阅读文字。','Softens background details for easier reading.')]
];
const modes=()=>[
  ['zen',t('原版','Original')],
  ['frost',t('深色整窗','Dark glass')],
  ['lite',t('浅色整窗','Light glass')],
  ['frame',t('仅框架','Frame only')],
];
const desktop=()=>t('桌面','Desktop');
const pathIcon=(d,size=16)=>`<svg aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="${d}"/></svg>`;
const pc=()=>pathIcon('M2 4h20v13H2zM12 17v4m-5 0h10');
const picture=()=>pathIcon('M3 4h18v16H3zM3 16l6-6 6 6 3-3 3 3m-6-8h1');
// Construct only this small preview. All names and backgrounds are synthetic.
// Changing the slider updates two CSS variables without rebuilding the SVG.
function preview(){
  const files=[
    [t('设计素材','Design assets'),'10:26'],
    [t('项目文档','Project files'),'09:48'],
    [t('屏幕截图','Screenshots'),'09:37'],
    [t('图片收藏','Photos'),'08:32'],
    [t('工作备份','Backups'),'08:05'],
  ];
  return `<div class="sg-preview" aria-hidden="true">
    <div class="sg-sample">
      <div class="sg-tabs">
        <span class="sg-tab">${pc()}${desktop()}<i>×</i></span>
        <span>＋</span><span class="sg-window-tools">−　 □　 ×</span>
      </div>
      <div class="sg-path"><span>←　→　↑</span>${icon('refresh')}
        <span class="sg-crumb">${pc()}<b>›</b>${t('此电脑','This PC')}<b>›</b>${desktop()}</span>
        <span class="sg-find">${t('搜索桌面','Search Desktop')}${pathIcon('M15 15l6 6m-4-11a7 7 0 1 1-14 0 7 7 0 0 1 14 0Z')}</span>
      </div>
      <div class="sg-toolbar"><span>⊕ &nbsp;${t('新建','New')} ﹀</span><i></i>
        ${pathIcon('M7 7 20 20M7 17 20 4M8 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0M8 19a3 3 0 1 1-6 0 3 3 0 1 1 6 0')}
        ${pathIcon('M9 8h12v14H9zM15 4V2H3v14h2')}${pathIcon('M15 5h4v16H5V5h4m0-2h6v4H9z')}
        <i></i><span>⇅ &nbsp;${t('排序','Sort')}</span><span>≡ &nbsp;${t('查看','View')}</span><span>···</span>
      </div>
      <div class="sg-pane"><aside>
        <span>${pathIcon('M3 12 12 4l9 8m-16-2v11h5v-6h4v6h5V10')}${t('主页','Home')}</span>
        <span aria-current="true">${pc()}${desktop()}</span>
        <span>${pathIcon('M12 2v14m-6-6 6 6 6-6M4 18v3h16v-3')}${t('下载','Downloads')}</span>
        <span>${pathIcon('M5 3h9l5 5v13H5zM14 3v6h5m-10 4h6m-6 4h6')}${t('文档','Documents')}</span>
        <span>${picture()}${t('图片','Pictures')}</span>
      </aside>
      <div class="sg-files">
        <div class="sg-labels"><span>${t('名称','Name')}</span><span>${t('修改日期','Date modified')}</span><span>${t('类型','Type')}</span></div>
        ${files.map(([name,time])=>`<div><span><i></i>${name}</span><span>2026/08/24 &nbsp;${time}</span><span>${t('文件夹','Folder')}</span></div>`).join('')}
      </div></div>
      <div class="sg-statusbar"><span>${t('5 个项目','5 items')}</span><span>☰&nbsp; ▦</span></div>
    </div>
  </div>`;
}
// This is a small material sample. Nothing here is a live notification,
// a desktop capture or a control for the user's wireless connection.
function shellPreview(){
  const pins=['explorer','search','settings','quickSettings','start','notifications'];
  return `<div class="sg-preview sg-panels-preview" aria-hidden="true">
    <div class="sg-glass sg-start-preview">
      <div class="sg-search-preview">${icon('search')}${t('搜索应用和文件','Find apps and files')}</div>
      <strong>${t('已固定','Pinned')}</strong>
      <div class="sg-pins">${pins.map(key=>`<span>${icon(key)}</span>`).join('')}</div>
      <div class="sg-start-footer">${pathIcon('M5 21v-2a7 5 0 1 1 14 0v2M16 7a4 4 0 1 1-8 0 4 4 0 0 1 8 0Z')}${pathIcon('M12 2v9M7 5a9 9 0 1 0 10 0')}</div>
    </div>
    <div class="sg-glass sg-notice-preview">
      <span class="sg-notice-mark">${icon('check')}</span>
      <div><strong>${t('文件已保存','File saved')}</strong><small>${t('刚刚','Just now')}</small></div>
    </div>
    <div class="sg-glass sg-quick-preview">
      <span>${pathIcon('M2 8q10-9 20 0M5 12q7-6 14 0M8 16q4-3 8 0M11 20h2')}</span>
      <span>${pathIcon('M5 6l13 12-6 4V2l6 5L5 18')}</span>
      <span>${pathIcon('M12 3a9 9 0 1 0 9 11 8 8 0 0 1-9-11Z')}</span>
      <div>${pathIcon('M8 9H3v6h5l5 5V4L8 9Zm9-1q3 4 0 8m3-11q5 7 0 14')}<i></i></div>
    </div>
  </div>`;
}
function target([key,,label]){
  return `<div class="sg-target" data-sg-key="${key}">
    <span class="sg-icon">${icon(key,21)}</span>
    <div><strong>${label}</strong><small id="sg-${key}"></small></div>
    ${toggle(false,label,'sg-'+key,true,false,'sg-'+key)}
  </div>`;
}
function view(){
  const title=t('系统玻璃','System glass');
  const back=t('返回桌面美化','Back to desktop styles');
  const master=t('启用系统玻璃','Enable system glass');
  const heading=t('系统面板材质','System panel material');
  const frameTitle=t('框架材质','Frame material');
  const mode=t('资源管理器样式','File Explorer appearance');
  const trans=t('整窗透光度','Transparency');
  const rows=targets();
  const useZen=t('应用 ZenDesktop 原版样式，保留六项开关','Apply the original ZenDesktop styles without changing which areas are enabled');
  return `<link rel="stylesheet" href="system-glass.css">
  <div class="settings-side-nav"><button type="button" class="settings-side-nav__back settings-side-nav__back--titlebar" data-action="back" aria-label="${back}" title="${back}">${titlebarBackIcon}</button></div>
  <div class="sg-scroll"><div class="sg-content">
    <header class="sg-heading"><h1>${title}</h1>
      <div class="sg-commands">
        <button type="button" class="sg-action sg-zen" data-sg-command="zen" title="${useZen}" aria-label="${useZen}">
          ${icon('zen')}${t('ZenDesktop 原版','ZenDesktop Original')}
        </button>
        <button type="button" class="sg-action" data-sg-command="reset">${icon('reset')}${t('恢复默认','Restore defaults')}</button>
      </div>
    </header>
    <section class="sg-targets sg-panel">
      <div class="sg-master">
        <div class="sg-status-line"><strong>${master}</strong>
          <span role="status" class="sg-engine" data-sg-engine hidden></span>
        </div>
        <button type="button" class="sg-action sg-refresh" data-sg-command="snapshot">${icon('refresh')}${t('刷新状态','Refresh status')}</button>
        ${toggle(false,master,'systemGlass-toggle',true,false,'sg-engine-note')}
      </div>
      <div class="sg-target-grid">${rows.map(target).join('')}</div>
      <p class="sg-explain" id="sg-engine-note" hidden></p>
    </section>
    <p class="sg-alert" aria-live="polite" hidden></p>
    <div class="sg-columns">
      <section class="sg-panel sg-appearance">
        <div class="sg-caption"><h2>${mode}</h2><small>${t('材质示意','Preview')}</small></div>
        ${preview()}
        <div role="group" aria-label="${mode}" class="sg-materials sg-mode">
          ${modes().map(([id,name])=>`<button type="button" data-sg-mode="${id}" aria-pressed="false" disabled>${name}</button>`).join('')}
        </div>
        <div class="sg-trans">
          <label for="sg-opacity">${trans}</label>
          <output for="sg-opacity" data-sg-value>77%</output>
          <input type="range" id="sg-opacity" data-sg-opacity min="45" max="100" step="1" value="77" aria-describedby="sg-opacity-note" disabled>
        </div>
        <div class="sg-frame" hidden>
          <span>${frameTitle}</span>
          <div role="group" aria-label="${frameTitle}" class="sg-materials">
            ${materials().map(([id,name])=>`<button type="button" data-sg-material="${id}" aria-pressed="false" disabled>${name}</button>`).join('')}
          </div>
        </div>
        <p id="sg-opacity-note"></p>
      </section>
      <section class="sg-panel sg-system">
        <div class="sg-caption"><h2>${heading}</h2><small>${t('材质示意','Preview')}</small></div>
        ${shellPreview()}
        <div role="group" aria-label="${heading}" class="sg-shell-options">
          ${panelStyles().map(([id,name])=>`<button type="button" data-sg-shell="${id}" aria-pressed="false" disabled><span class="sg-swatch" aria-hidden="true"></span>${name}</button>`).join('')}
        </div>
        <p data-sg-description></p>
      </section>
    </div>
  </div></div>`;
}
// The engine reports its state independently from the per-target bit mask.
// An enabled module can be waiting for the corresponding window to open.
function engineStatus(data,offline){
  if(offline)return ['',t('状态未知','Status unknown')];
  if(!data.enabled){
    if(data.glassStatus==='pending')return ['pending',t('正在关闭 Windhawk','Stopping Windhawk')];
    if(['failed','conflict'].includes(data.glassStatus))return ['limited',t('未能确认引擎已退出，请刷新状态','Could not confirm shutdown. Refresh status.')];
    return ['',t('已关闭','Off')];
  }
  switch(data.glassStatus){
    case 'active':return ['applied',t('Windhawk 引擎已启动','Windhawk running')];
    case 'pending':return ['pending',t('正在配置 Windhawk','Configuring Windhawk')];
    case 'missing':return ['limited',t('未找到 Windhawk 组件','Windhawk components missing')];
    case 'failed':return ['limited',t('Windhawk 加载失败','Windhawk failed to start')];
    case 'conflict':return ['limited',t('检测到模块冲突','Module conflict')];
    case 'off':return ['',t('Windhawk 未启动','Windhawk inactive')];
    default:return ['',t('等待引擎状态','Waiting for engine status')];
  }
}
function engineNote(data,offline){
  if(offline)return t('恢复连接后可刷新各窗口的状态。','Refresh the window status when the connection returns.');
  if(data.enabled){
    switch(data.glassStatus){
      case 'failed':return t('请刷新状态重试。如果仍无法启动，请检查 Windhawk 安装。','Refresh to retry. If the problem persists, check the Windhawk installation.');
      case 'missing':return t('请检查安装目录，确认 Windhawk 和系统玻璃模块完整。','Check the installation folder for Windhawk and the glass modules.');
      case 'conflict':return t('请先停用其他工具中的同类美化模块，再刷新状态。','Turn off competing style modules, then refresh the status.');
    }
  }
  return '';
}
function status(data,key,bit,offline){
  if(offline)return ['',t('状态未知','Unknown')];
  if(!data[key])return ['',t('已关闭','Off')];
  if(!data.enabled)return ['',t('随总开关启用','Ready when enabled')];
  const frame=key==='explorer'&&data.explorerMode==='frame';
  const active=!!(data.applied&bit),limited=!!(data.unavailable&bit);
  const state=key==='explorer'?(data.explorerStatus??data.glassStatus):data.glassStatus;
  if(frame){
    if(limited)return ['limited',active?t('部分窗口受限','Some windows unavailable'):t('当前窗口不支持系统材质','Backdrop not supported')];
    if(active)return ['applied',t('系统已接受框架材质','Frame backdrop accepted')];
    return ['',state==='pending'?t('正在切换框架材质','Switching backdrop'):t('等待打开资源管理器','Waiting for File Explorer')];
  }
  if(active&&limited)return ['limited',t('部分窗口受限','Some windows unavailable')];
  if(active&&state==='active')return ['applied',t('主题模块已启用','Style module enabled')];
  // The global status may report a fault on a different target.
  if(active&&key!=='explorer'&&state!=='pending'&&state!=='off'&&state!==undefined)
    return ['applied',t('主题模块已启用','Style module enabled')];
  switch(state){
    case 'missing':return ['limited',t('未找到主题组件','Style component missing')];
    case 'failed':return ['limited',t('模块加载失败','Module failed to load')];
    case 'conflict':return ['limited',t('美化模块冲突','Conflicting style module')];
    case 'pending':return ['pending',t('正在加载模块','Loading module')];
    case 'off':return ['',t('模块未启动','Module inactive')];
    case undefined:return ['',t('等待状态刷新','Waiting for status')];
    default:return limited?['limited',t('模块未能启用','Module unavailable')]:['',t('等待模块启用','Waiting for module')];
  }
}

export function mountSystemGlass(root,send){
  root.innerHTML=view();
  const panel=root.querySelector('.sg-content'),alert=root.querySelector('.sg-alert');
  const engine=root.querySelector('[data-sg-engine]'),note=root.querySelector('#sg-engine-note');
  const rows=targets().map(([key,bit])=>[key,bit,root.querySelector(`[data-sg-key="${key}"]`)]);
  const controls=root.querySelectorAll('button:not([data-action="back"])');
  const choices=root.querySelectorAll('[data-sg-material]');
  const frameControls=root.querySelector('.sg-frame'),styles=root.querySelectorAll('[data-sg-shell]');
  const appearance=root.querySelectorAll('[data-sg-mode]');
  const slider=root.querySelector('#sg-opacity'),output=root.querySelector('[data-sg-value]');
  const track=root.querySelector('.sg-trans'),hint=root.querySelector('#sg-opacity-note');
  const preview=root.querySelector('.sg-appearance .sg-preview');
  const zen=root.querySelector('[data-sg-command="zen"]');
  let current=null,editing=false,submitted=null;
  function paint(value){
    if(slider.valueAsNumber!==value) slider.value=String(value);
    slider.setAttribute('aria-valuetext',value+'%');
    slider.style.setProperty('--sg-progress',(value-45)*100/55+'%');
    output.value=value+'%';
    preview.style.setProperty('--sg-transmission',String(value/100));
  }
  slider.addEventListener('input',()=>{
    if(slider.disabled||!current)return;
    editing=true;
    paint(slider.valueAsNumber);
  });
  slider.addEventListener('change',()=>{
    if(slider.disabled||!current)return;
    editing=false;
    const value=slider.valueAsNumber;
    if(value===current.explorerOpacity)return;
    submitted=value;
    send('set',{key:'explorerOpacity',value});
  });
  slider.addEventListener('pointercancel',()=>{
    editing=false;
    if(current)paint(current.explorerOpacity);
  });
  root.addEventListener('click',event=>{
    const button=event.target.closest('button');
    if(!button||button.disabled||!current)return;
    const field=button.closest('[data-sg-key]')?.dataset.sgKey;
    const {sgMode:mode,sgShell:shell}=button.dataset;
    if(button.dataset.sgCommand)send(button.dataset.sgCommand);
    else if(rows.some(([key])=>key===field))send('set',{key:field,value:!current[field]});
    else if(shell&&shell!==current.shellStyle)send('set',{key:'shellStyle',value:shell});
    else if(mode&&mode!==current.explorerMode)send('set',{key:'explorerMode',value:mode});
    else if(button.dataset.sgMaterial&&Number(button.dataset.sgMaterial)!==current.material)
      send('set',{key:'material',value:Number(button.dataset.sgMaterial)});
  });
  return {sync(data,phase){
    current={explorerMode:'zen',explorerOpacity:77,shellStyle:'zen',search:data.start,quickSettings:data.notifications,...data};
    if(!Object.hasOwn(data,'search')){
      for(const key of ['applied','unavailable']){
        current[key]|=(data[key]&1?16:0)|(data[key]&4?32:0);
      }
    }
    const pending=phase==='loading'||phase==='saving',offline=phase==='unavailable';
    panel.setAttribute('aria-busy',String(pending));
    for(const button of controls)button.disabled=pending||(offline&&button.dataset.sgCommand!=='snapshot');
    const [engineTone,engineText]=engineStatus(current,offline);
    engine.dataset.tone=engineTone;
    engine.hidden=!current.enabled&&!offline&&!engineTone;
    engine.textContent=engineText;
    note.textContent=engineNote(current,offline);
    note.hidden=!note.textContent;
    const original=current.explorerMode==='zen'&&current.shellStyle==='zen'&&current.explorerOpacity===77;
    zen.dataset.selected=String(original);
    for(const [key,bit,row] of rows){
      const button=row.querySelector('button'),label=row.querySelector('small');
      const on=!!current[key];
      button.setAttribute('aria-checked',String(on));
      button.classList.toggle('checked',on);
      const [tone,text]=status(current,key,bit,offline);
      label.dataset.tone=tone;
      label.textContent=text;
    }
    for(const choice of choices)choice.setAttribute('aria-pressed',String(Number(choice.dataset.sgMaterial)===current.material));
    for(const choice of appearance)choice.setAttribute('aria-pressed',String(choice.dataset.sgMode===current.explorerMode));
    const frame=current.explorerMode==='frame';
    panel.dataset.material=current.material;
    panel.dataset.mode=current.explorerMode;
    panel.dataset.style=current.shellStyle;
    track.hidden=frame;
    frameControls.hidden=!frame;
    for(const choice of choices)choice.disabled=!frame||pending||offline;
    for(const button of styles)button.setAttribute('aria-pressed',String(button.dataset.sgShell===current.shellStyle));
    slider.disabled=pending||offline||frame;
    if(phase!=='saving')submitted=null;
    if(slider.disabled||phase==='error')editing=false;
    if(!editing)paint(submitted??current.explorerOpacity);
    hint.textContent=frame?materials().find(([id])=>id===current.material)[2]+' '+t('仅应用于窗口框架。','Applies to the window frame only.'):
      current.explorerMode==='zen'?t('色调跟随系统。原版透光度为 77%，数值越大，背景越通透。','Follows the system colour. The original uses 77% transparency. Higher values reveal more of the background.'):
      t('数值越大，背景越通透。','Higher values show more of the background.');
    root.querySelector('[data-sg-description]').textContent=panelStyles().find(([id])=>id===current.shellStyle)[2];
    alert.textContent=offline?t('桌面服务未响应，请刷新状态重试。','Desktop service unavailable. Refresh status to retry.')
      :phase==='error'?t('未能保存设置，请检查数据目录权限。','Could not save settings. Check the data folder permissions.'):'';
    alert.hidden=!alert.textContent;
  }};
}
