import {t} from './localization.js';
import {toggle,titlebarBackIcon,escapeHTML as h} from './dom.js';
import {settingsRange,syncSettingsRange} from './settings-range.js';

const defaults={position:0,material:0,offsetX:0,offsetY:0,radius:15,fontSize:13,width:316,opacity:85,accent:0x6769ee};
const colors=[0x6769ee,0x418cf6,0x37bba5,0xf4ba54,0xf17884,0xab75ef];
const hex=rgb=>'#'+rgb.toString(16).padStart(6,'0');
const clamp=(n,min,max)=>Math.max(min,Math.min(max,n));
const symbols={
  clip:'<rect x="8" y="2" width="8" height="5" rx="2"/><path d="M8 4.5H6a2.5 2.5 0 0 0-2.5 2.5v12.5A2.5 2.5 0 0 0 6 22h12a2.5 2.5 0 0 0 2.5-2.5V7A2.5 2.5 0 0 0 18 4.5H16M8 12h8m-8 4h6"/>',
  reset:'<path d="M3 11a9 9 0 1 1 2.64 7.36M3 4v7h7"/>',
  clear:'<path d="M3 6h18M9 6V3h6v3m-9 0 1 15h10l1-15M10 10v7m4-7v7"/>',
  check:'<path d="m5 12 4.5 4.5L19 7"/>',
  mouse:'<rect x="5" y="2" width="14" height="20" rx="7"/><path d="M12 6v4"/>',
  lock:'<rect x="4" y="10" width="16" height="12" rx="3"/><path d="M7 10V7a5 5 0 0 1 10 0v3m-5 5v2"/>',
};
const icon=(key,size=16)=>`<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${symbols[key]}</svg>`;
const button=(cmd,label,glyph='',className='')=>`<button type="button" class="cb-btn ${className}" data-cb="${cmd}">${glyph?icon(glyph):''}${h(label)}</button>`;
const positions=()=>[t('输入光标旁','Text caret'),t('鼠标旁','Mouse pointer'),t('当前屏居中','Screen center'),t('当前屏底部居中','Bottom center'),t('当前屏右下角','Bottom right')];
const materials=()=>[t('液态玻璃','Liquid glass'),t('磨砂玻璃','Frosted glass'),t('亚克力','Acrylic'),t('无材质','None')];
const ranges=()=>({
  pasteLimit:[t('最多保留','History limit'),1,50,t(' 条',' items')],
  width:[t('面板宽度','Panel width'),260,480,' px'],
  radius:[t('圆角','Corner radius'),0,28,' px'],
  fontSize:[t('文字大小','Text size'),11,18,' px'],
  opacity:[t('背景不透明度','Background opacity'),20,100,'%'],
  offsetX:[t('水平偏移','Horizontal offset'),-400,400,' DIP'],
  offsetY:[t('垂直偏移','Vertical offset'),-400,400,' DIP'],
});
function range(key){
  const [title,min,max,unit]=ranges()[key];
  return settingsRange('cb-'+key,title,defaults[key]??5,min,max,unit,true,'clipboard',key);
}
function markup(){
  return `<link rel="stylesheet" href="clipboard.css">
    <div class="settings-side-nav"><button type="button" class="settings-side-nav__back settings-side-nav__back--titlebar" data-action="back" aria-label="${t('返回桌面美化','Back to desktop styles')}">${titlebarBackIcon}</button></div>
    <div class="cb-scroll"><div class="cb-inner" aria-busy="true">
      <header class="cb-line cb-heading"><h1>${t('剪贴板','Clipboard')}</h1>${button('reset',t('恢复默认外观','Reset appearance'),'reset')}</header>
      <div class="cb-alert cb-line" role="alert" hidden><span></span>${button('retry',t('重试','Retry'))}</div>
      <section class="cb-card cb-master">
        <div class="cb-line cb-enable">
          <span class="cb-icon">${icon('clip',22)}</span>
          <div><h2>${t('长按 Ctrl+V 选择粘贴','Hold Ctrl+V to pick a clip')}</h2>
            <p id="cb-instructions">${t('按住 Ctrl 和 V 打开列表，滚动鼠标滚轮或再按 V 切换，松开两键粘贴。按 Esc 取消。','Hold Ctrl and V to open the list. Scroll or press V again to switch. Release both keys to paste. Esc cancels.')}</p>
          </div>
          ${toggle(false,t('长按 Ctrl+V 选择粘贴','Hold Ctrl+V to pick a clip'),'clipboard-toggle',true,false,'cb-instructions')}
        </div>
        <div class="cb-history">
          ${range('pasteLimit')}
          <div class="cb-info cb-line"><div><strong class="cb-count"></strong>
            <p>${t('调低上限会移除超出的旧记录。','Lowering the limit drops the oldest clips.')}</p></div>
            ${button('clear',t('清空记录','Clear history'),'clear')}</div>
        </div>
      </section>
      <div class="cb-columns">
        <section class="cb-card cb-visual">
          <div class="cb-line"><h2>${t('浮窗预览','Popup preview')}</h2><span class="cb-muted">${t('仅使用示例文本','Sample text only')}</span></div>
          <div class="cb-preview" tabindex="0" role="listbox" aria-label="${t('粘贴预览，滚动滚轮或按 V 切换','Paste preview. Scroll or press V to switch')}" aria-describedby="cb-preview-help">
            <div class="cb-desk" aria-hidden="true">
              <i></i><i></i><i></i>
            </div>
            <span class="cb-caret" aria-hidden="true"></span>
            <svg class="cb-pointer" width="18" height="22" viewBox="0 0 16 19" aria-hidden="true"><path d="M1 1 14 11 8 12 5 17Z" fill="#fff" stroke="#171727" stroke-width="1.3" stroke-linejoin="round"/></svg>
            <div class="cb-popup" aria-hidden="false">
              <div class="cb-popup-head" aria-hidden="true">${icon('clip',17)}<strong>${t('剪贴板','Clipboard')}</strong><small></small></div>
              <div class="cb-items"></div><div class="cb-rail"><b></b></div>
              <div class="cb-popup-foot" aria-hidden="true">${t('V / 滚轮切换 · 松开粘贴 · Esc 取消','V / scroll to switch · Release to paste · Esc to cancel')}</div>
            </div>
          </div>
          <div id="cb-preview-help">${icon('mouse',14)}${t('在预览中滚动滚轮或按 V 试选','Scroll or press V in the preview to try it')}</div>
          <div class="cb-position cb-line">
            <label for="cb-position-select">${t('显示位置','Position')}</label>
            <select id="cb-position-select" aria-label="${t('显示位置','Position')}" disabled>${positions().map((name,i)=>`<option value="${i}">${name}</option>`).join('')}</select>
          </div>
          <div class="cb-offsets">${range('offsetX')}${range('offsetY')}</div>
        </section>
        <section class="cb-card cb-looks">
          <h2>${t('浮窗外观','Appearance')}</h2>
          <div class="cb-materials" role="group" aria-label="${t('材质设置','Material')}">
            ${materials().map((name,i)=>`<button type="button" data-cb-material="${(i+1)%4}" aria-pressed="false" disabled>${name}</button>`).join('')}
          </div>
          <div class="cb-style-ranges">${range('width')}${range('radius')}${range('fontSize')}${range('opacity')}</div>
          <div class="cb-tint">
            <label for="cb-accent">${t('选中高亮色','Highlight color')}</label>
            <div class="cb-line">
              <div class="cb-palette" role="group" aria-label="${t('预设颜色','Preset colors')}">
              ${colors.map(c=>`<button type="button" aria-label="${hex(c).toUpperCase()}" aria-pressed="false" data-cb-accent="${c}" style="--chip:${hex(c)}" disabled>${icon('check',17)}</button>`).join('')}
              </div>
              <label class="cb-custom" title="${t('自定义颜色','Custom color')}">
                <input id="cb-accent" type="color" aria-label="${t('自定义高亮色','Custom highlight color')}" value="#6769ee" disabled><span>#6769EE</span>
              </label>
            </div>
          </div>
        </section>
      </div>
      <p class="cb-privacy">${icon('lock',15)}<span>${t('仅在本机内存中保留开启后复制的文本。锁屏、关闭功能或退出 Lens 后清空。','Only text copied after enabling is kept in memory on this PC. Locking Windows, turning this off or quitting Lens clears it.')}</span></p>
      <dialog class="cb-dialog" aria-labelledby="cb-clear-label">
        <h2 id="cb-clear-label">${t('清空剪贴板记录？','Clear clipboard history?')}</h2>
        <p>${t('只清空 Lens 快捷粘贴列表，系统剪贴板和灵动岛工具中的记录会保留。','Only Lens quick-paste history will be cleared. The Windows clipboard and Dynamic Island history will stay unchanged.')}</p>
        <div class="cb-line">${button('cancel-clear',t('取消','Cancel'))}${button('confirm-clear',t('清空记录','Clear history'),'','cb-danger')}</div>
      </dialog>
    </div></div>`;
}

// Synthetic data only. Never read clipboard text, file names or screen contents.
function previewController(screen){
  const panel=screen.querySelector('.cb-popup'),list=screen.querySelector('.cb-items');
  const count=screen.querySelector('.cb-popup small'),rail=screen.querySelector('.cb-rail');
  const samples=[
    t('会议纪要已整理好，请查收。','The meeting notes are ready.'),
    t('周五下午三点，项目进度讨论','Project review, Friday at 3 pm'),
    t('整理本周工作计划','Plan for this week'),
    'D:\\Projects\\Lens\\docs',
    t('周末一起去骑行吧！','Let’s go cycling this weekend!'),
    t('设计稿已更新','The design has been updated.'),
    t('明早十点到图书馆','Library, tomorrow at 10 am'),
  ];
  let look={...defaults},limit=5,selected=1,drift=0,wheelAt=0;
  function size(){
    const w=screen.clientWidth,h=screen.clientHeight;
    if(!w||!h)return;
    const rows=Math.min(5,limit),pitch=look.fontSize+20,boxHeight=70+rows*pitch;
    const scale=Math.min(.86,(w-24)/look.width,(h-30)/(70+5*pitch));
    const boxW=look.width*scale,boxH=boxHeight*scale;
    const roomX=w-boxW-24,roomY=h-boxH-24;
    const origin=[[.20,.38],[.76,.25],[.5,.5],[.5,1],[1,1]][look.position];
    const anchorX=12+roomX*origin[0],anchorY=12+roomY*origin[1];
    screen.style.setProperty('--cb-marker-x',anchorX+'px');
    screen.style.setProperty('--cb-marker-y',anchorY+'px');
    panel.style.left=clamp(anchorX+look.offsetX*scale,7,w-boxW-7)+'px';
    panel.style.top=clamp(anchorY+look.offsetY*scale,7,h-boxH-7)+'px';
    panel.style.width=look.width+'px';
    panel.style.height=boxHeight+'px';
    panel.style.transform='scale('+scale+')';
    panel.style.setProperty('--cb-pitch',pitch+'px');
    rail.style.height=(rows*pitch-8)+'px';
  }
  function render(){
    const from=clamp(selected-2,0,Math.max(0,limit-5)),length=Math.min(5,limit);
    count.textContent=(selected+1)+' / '+limit;
    list.replaceChildren();
    for(let i=from;i<from+length;++i){
      const row=screen.ownerDocument.createElement('div');
      row.className='cb-item';row.id='cb-preview-item-'+i;row.setAttribute('role','option');
      row.setAttribute('aria-selected',String(selected===i));row.setAttribute('aria-posinset',String(i+1));
      row.setAttribute('aria-setsize',String(limit));
      const badge=screen.ownerDocument.createElement('b'),text=screen.ownerDocument.createElement('bdi');
      badge.textContent=String(i+1);
      text.textContent=samples[i%samples.length]+(i>=samples.length?' · '+(i+1):'');
      row.append(badge,text);list.append(row);
    }
    screen.setAttribute('aria-activedescendant','cb-preview-item-'+selected);
    rail.hidden=length===limit;
    const track=(look.fontSize+20)*length-8,thumb=Math.max(18,track*length/limit);
    rail.firstChild.style.top=((track-thumb)*from/Math.max(1,limit-length))+'px';
    rail.firstChild.style.height=thumb+'px';
  }
  function change(delta){
    selected=(selected+delta+limit)%limit;render();
  }
  function key(event){
    if(event.ctrlKey||event.altKey||event.metaKey)return;
    const step=event.key.toLowerCase()==='v'||event.key==='ArrowDown'?1:event.key==='ArrowUp'?-1:0;
    if(!step)return;
    event.preventDefault();event.stopPropagation();
    if(!event.repeat)change(step);
  }
  function wheel(event){
    if(!event.deltaY||event.ctrlKey||event.metaKey||event.altKey)return;
    event.preventDefault();event.stopPropagation();
    if(event.timeStamp-wheelAt>220||drift*event.deltaY<0)drift=0;
    wheelAt=event.timeStamp;
    drift+=event.deltaY*(event.deltaMode===1?24:event.deltaMode===2?120:1);
    if(Math.abs(drift)>=32){change(Math.sign(drift));drift=0;}
  }
  function click(event){
    const item=event.target.closest('.cb-item');
    if(item){selected=Number(item.getAttribute('aria-posinset'))-1;render();}
    screen.focus({preventScroll:true});
  }
  function update(value,n){
    look=value;limit=n;selected=Math.min(selected,limit-1);
    const components=[16,8,0].map(shift=>((look.accent>>shift)&255)/255)
      .map(c=>c<=.04045?c/12.92:Math.pow((c+.055)/1.055,2.4));
    const luma=.2126*components[0]+.7152*components[1]+.0722*components[2];
    const fill=look.material?'8 10 25':'20 21 28';
    const alpha=look.opacity*[1,.66,.56,.45][look.material]/100;
    panel.style.setProperty('--cb-fill','rgb('+fill+' / '+alpha+')');
    panel.style.setProperty('--cb-radius',look.radius+'px');
    panel.style.setProperty('--cb-row-radius',Math.min(10,look.radius*.55)+'px');
    panel.style.setProperty('--cb-font',look.fontSize+'px');
    const mid=luma>.179&&luma<.23;
    const selectedColor=mid?[16,8,0].reduce((rgb,shift)=>rgb|(Math.round(((look.accent>>shift)&255)*.87)<<shift),0):look.accent;
    const pale=[16,8,0].reduce((rgb,shift)=>rgb|(Math.floor((((look.accent>>shift)&255)+255)/2)<<shift),0);
    const darkInk=!mid&&luma>.179;
    panel.style.setProperty('--cb-pale-ink',hex(pale));
    panel.style.setProperty('--cb-tick',darkInk?'#000':hex(pale));
    panel.style.setProperty('--cb-number',darkInk?'#ffffff33':'#06070d33');
    panel.style.setProperty('--cb-frame',luma<.035?'inset 0 0 0 1px '+hex(pale):'none');
    panel.style.setProperty('--cb-dimming',alpha<.47?'rgb(16 17 28 / '+(.44-alpha*.46)+')':'transparent');
    panel.style.setProperty('--cb-shadow',alpha<.68?'0 1px 1px #000d':'none');
    panel.style.setProperty('--cb-highlight',hex(selectedColor));
    panel.style.setProperty('--cb-ink',darkInk?'#000':'#fff');
    screen.dataset.material=String(look.material);screen.dataset.position=String(look.position);
    size();render();
  }
  const observer=new ResizeObserver(size);
  observer.observe(screen);
  screen.addEventListener('wheel',wheel,{passive:false});
  screen.addEventListener('keydown',key);
  screen.addEventListener('click',click);
  return {update,dispose(){
    observer.disconnect();screen.removeEventListener('wheel',wheel);
    screen.removeEventListener('keydown',key);screen.removeEventListener('click',click);
  }};
}
export function mountClipboard(root,send,refreshChoices=()=>{}){
  root.classList.add('ld-clipboard');root.innerHTML=markup();
  const el=selector=>root.querySelector(selector);
  const inner=el('.cb-inner'),alert=el('.cb-alert'),dialog=el('.cb-dialog');
  const enable=el('[data-action="clipboard-toggle"]'),position=el('#cb-position-select');
  const clear=el('[data-cb="clear"]'),reset=el('[data-cb="reset"]'),color=el('#cb-accent');
  const palette=[...root.querySelectorAll('[data-cb-accent]')];
  const modes=[...root.querySelectorAll('[data-cb-material]')];
  const preview=previewController(el('.cb-preview')),limits=ranges();
  let last=null,pending=null,disposed=false,signature='';
  const blocked=()=>disposed||!last||last.error==='offline'||!!pending;
  const lookOf=data=>({...defaults,...data?.pasteAppearance});
  const limitOf=data=>data?.pasteLimit??5;
  function tint(rgb){
    const current=hex(rgb);
    color.value=current;color.nextElementSibling.textContent=current.toUpperCase();
    for(const preset of palette)preset.setAttribute('aria-pressed',String(Number(preset.dataset.cbAccent)===rgb));
  }
  function issue(action,fields={}){
    if(blocked())return;
    send(action,fields);
  }
  function saveLook(look){
    if(blocked()||!last.pasteAppearance)return;
    if(Object.keys(defaults).every(key=>look[key]===last.pasteAppearance[key]))return;
    pending={action:'pasteAppearance',look};send('pasteAppearance',{value:look});
  }
  function setAppearance(key,value){
    if(blocked())return;
    if(key==='pasteLimit'){
      if(!Number.isInteger(value)||value<1||value>50||value===last.pasteLimit)return;
      pending={action:'pasteLimit',limit:value};send('pasteLimit',{value});
    }else if(Object.hasOwn(defaults,key)&&Number.isInteger(value))saveLook({...lookOf(last),[key]:value});
  }
  function updateCount(n){
    if(disposed||!Number.isInteger(n)||n<0||n>50)return;
    if(last)last={...last,pasteCount:n};
    clear.disabled=blocked()||!n||!last?.pasteHistory;
    if(dialog.open&&clear.disabled)dialog.close();
    el('.cb-count').textContent=last&&last.error!=='offline'
      ?t('当前记录 '+n+' 条',n+' '+(n===1?'clip':'clips')+' in memory'):t('暂无记录','No clips yet');
  }
  function sync(data,action=''){
    if(disposed)return;
    last=data;
    if(!action)pending=null;
    else if(!pending)pending={action};
    const unavailable=data?.error==='offline',loading=!!action;
    const disabled=loading||!data||unavailable,locked=disabled||!data?.pasteAppearance;
    const look=pending?.look||lookOf(data),limit=pending?.limit??limitOf(data);
    const active=!!data?.pasteHistory,total=data?.pasteCount??0;
    inner.setAttribute('aria-busy',String(loading));
    const error=unavailable?t('剪贴板设置暂不可用，请重试。','Clipboard settings are unavailable. Try again.'):
      data?.error==='pasteUnavailable'?t('无法启用快捷粘贴，请检查快捷键是否被占用。','Quick paste could not start. Check for conflicting shortcuts.'):
      data?.error==='pasteSettings'?t('设置保存失败，已恢复之前的值。','Could not save settings. Previous values restored.'):'';
    alert.hidden=!error;alert.firstElementChild.textContent=error;alert.querySelector('button').hidden=!unavailable;
    enable.disabled=disabled||typeof data?.pasteHistory!=='boolean';
    enable.setAttribute('aria-checked',String(active));enable.classList.toggle('checked',active);
    updateCount(total);
    // Snapshots can arrive for notifications unrelated to the picker. A
    // changed item count alone must not move an active slider or reset focus.
    const next=JSON.stringify([look,limit,disabled,locked,data?.pasteLimit!=null]);
    if(next===signature&&!error)return;
    signature=next;
    reset.disabled=locked;position.disabled=locked;position.value=String(look.position);
    for(const control of modes){
      control.disabled=locked;
      control.setAttribute('aria-pressed',String(Number(control.dataset.cbMaterial)===look.material));
    }
    refreshChoices();
    for(const [key,[,min,max,unit]] of Object.entries(limits)){
      const isLimit=key==='pasteLimit';
      syncSettingsRange(root,'cb-'+key,isLimit?limit:look[key],min,max,unit,isLimit?disabled||!data?.pasteLimit:locked);
    }
    color.disabled=locked;
    for(const button of palette)button.disabled=locked;
    tint(look.accent);preview.update(look,limit);
  }
  function click(event){
    const target=event.target.closest('[data-cb],[data-cb-material],[data-cb-accent],[data-action="clipboard-toggle"]');
    if(!target||target.disabled||disposed)return;
    const intent=target.dataset.cb;
    if(intent==='retry'){send('snapshot');return;}
    if(intent==='cancel-clear'){dialog.close();return;}
    if(blocked())return;
    if(target===enable){
      event.stopPropagation();issue('pasteHistory',{value:!last.pasteHistory});return;
    }
    if(intent==='clear'){dialog.showModal();return;}
    if(intent==='confirm-clear'){dialog.close();issue('clearPasteHistory');return;}
    if(intent==='reset'){saveLook({...defaults});return;}
    if(target.hasAttribute('data-cb-material'))setAppearance('material',Number(target.dataset.cbMaterial));
    if(target.hasAttribute('data-cb-accent'))setAppearance('accent',Number(target.dataset.cbAccent));
  }
  function change(event){
    if(event.target===position)setAppearance('position',Number(position.value));
    if(event.target===color)setAppearance('accent',parseInt(color.value.slice(1),16));
  }
  function input(event){
    if(blocked())return;
    const target=event.target;
    if(target===color){
      if(event.type==='input'){
        const rgb=parseInt(color.value.slice(1),16);
        tint(rgb);preview.update({...lookOf(last),accent:rgb},limitOf(last));
      }
      return;
    }
    if(!target.matches('[data-setting-slider],[data-setting-number]'))return;
    const key=target.id.slice(3).split('-')[0];
    const value=target.valueAsNumber;
    const revert=event.type==='focusout'||event.key==='Escape'||event.key==='Enter';
    if(revert||!Number.isInteger(value)||value<Number(target.min)||value>Number(target.max)){
      preview.update(lookOf(last),limitOf(last));
    }else if(event.type==='input'){
      preview.update(key==='pasteLimit'?lookOf(last):{...lookOf(last),[key]:value},key==='pasteLimit'?value:limitOf(last));
    }
  }
  root.addEventListener('click',click);
  root.addEventListener('change',change);
  for(const type of ['input','focusout','keydown'])root.addEventListener(type,input);
  sync(null,'snapshot');
  return {
    sync,busy:action=>sync(last,action),offline:()=>sync({error:'offline'}),setAppearance,updateCount,
    dispose(){
      disposed=true;last=pending=null;
      if(dialog.open)dialog.close();
      preview.dispose();
      root.removeEventListener('click',click);root.removeEventListener('change',change);
      for(const type of ['input','focusout','keydown'])root.removeEventListener(type,input);
    },
  };
}
