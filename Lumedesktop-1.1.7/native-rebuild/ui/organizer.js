import {settingsFrame,settingsSelect,settingsGroup,syncSettingsSelect,settingsReset,syncSettingsControlBusy} from './settings-frame.js';
import {glassSettingsSection} from './glass-settings.js';
import {escapeHTML,toggle} from './dom.js';
import {t} from './localization.js';
import {organizerDisplayedEnabled} from './state.js';
import {settingsRange,syncSettingsRange} from './settings-range.js';
const materials=()=>[['liquid-glass',t('液态玻璃','Liquid glass')],['frosted-glass',t('磨砂玻璃','Frosted glass')],['acrylic',t('亚克力材质','Acrylic')],['none',t('无材质','No material')]];
export function organizerStatus(state){
  if(state.organizerStatus==='saving')return typeof state.organizerPending==='boolean'
    ? state.organizerPending?t('正在开启...','Starting...'):t('正在关闭...','Stopping...')
    : '';
  if(state.organizerStatus==='loading')return t('正在读取设置...','Loading settings...');
  if(state.organizerStatus==='unavailable')return t('桌面宿主未连接，图标收纳设置未保存','Desktop host disconnected. Icon organizer settings were not saved.');
  if(state.organizerStatus==='error')return {
    runtime:t('图标收纳启动失败，请检查安装文件','Could not start the icon organizer. Check the installation files.'),save:t('图标收纳设置保存失败，已恢复此前设置，请重试','Could not save icon organizer settings. Previous settings restored. Please try again.'),
    rollback:t('图标收纳恢复失败，请重新开启图标收纳','Could not restore the icon organizer. Enable the widget again.'),editor:t('收纳标题编辑器启动失败，请重试','Could not open the organizer title editor. Please try again.'),
    open:t('无法打开收纳项目，请检查默认应用和访问权限','Could not open the item. Check the default app and access permissions.'),invalid:t('收纳项目无效，请选择有效的本地文件或文件夹','Invalid item. Select a valid local file or folder.'),
    recycle:t('部分图标未移入回收站，已保留在收纳中','Some icons could not be recycled and remain in the collection.'),
    target:t('收纳项目不存在或无法访问，请检查原文件','The item is missing or inaccessible. Check the original file.'),limit:t('收纳框数量已达上限，请合并或关闭空收纳框后重试','The collection limit has been reached. Merge collections or close empty collections and try again.'),
  }[state.organizerError]||t('图标收纳配置读取失败，当前使用默认设置；尚未保存','Could not load icon organizer settings. Using defaults; not yet saved.');
  if(state.organizerLoadStatus==='recovered')return t('已从备份恢复图标收纳配置，尚未保存到主配置','Icon organizer settings restored from backup; not yet saved to the main configuration.');
  if(state.organizerMaterialStatus==='transparent-fallback')return t('当前使用兼容材质','Using a compatible material.');
  return '';
}
export function organizerNotice(state,{previousStatus,hasInlineStatus=false}={}){
  if(hasInlineStatus)return null;
  if(['error','unavailable','recovered'].includes(state.organizerStatus))return organizerStatus(state);
  if(state.organizerStatus==='saved'&&previousStatus==='saving')return !state.organizer.enabled&&!state.organizer.running
    ?t('图标收纳已关闭','Icon organizer closed')
    :t('图标收纳设置已应用并保存','Icon organizer settings applied and saved');
  return null;
}
const marks={
  folder:'<path d="M3 7V5.4A1.4 1.4 0 0 1 4.4 4h5.4l2.1 2.5h7.7A1.4 1.4 0 0 1 21 8v10.6a1.4 1.4 0 0 1-1.4 1.4H4.4A1.4 1.4 0 0 1 3 18.6V7Zm0 2h18"/>',
  add:'<path d="M12 5v14M5 12h14"/>',
  detach:'<path d="M8 7V4h12v12h-3M4 10h10v10H4Zm13-3-6 6M14 7h3v3"/>',
  edit:'<path d="m14 5 5 5M4 20l4-1 12-12a2 2 0 0 0 0-3 2 2 0 0 0-3 0L5 16z"/>',
  trash:'<path d="M3 6h18M9 6V3h6v3M6 6l1 14h10l1-14M10 10v6m4-6v6"/>',
  on:'<path d="M2 12s3-7 10-7 10 7 10 7-3 7-10 7S2 12 2 12Z"/><circle cx="12" cy="12" r="3"/>',
  off:'<path d="M3 3l18 18M9 5.5q8-2 13 6.5l-3 4M6 7l-4 5c3 5 7 8 13 6M10 10q-2 4 4 4"/>'
};
const symbol=key=>`<svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${marks[key]}</svg>`;
function groupsOf(p) {
  const groups=new Map();
  for (const c of p.collections) {
    const id=c.hostId||c.id;
    if(!groups.has(id))groups.set(id,[]);
    groups.get(id).push(c);
  }
  return groups;
}
const chosen=p=>p.collections.find(c=>c.id===(p.selectedCollectionId??'default'))||p.collections[0];
const shown=(p,c)=>p.enabled&&(c.visible??c.enabled);
const h=escapeHTML;
function groupGrid(p){
  const active=chosen(p);
  return Array.from(groupsOf(p),([id,rows],index)=>{
    const row=rows.find(c=>c.active)||rows[0];
    const visible=shown(p,row);
    const selected=(active.hostId||active.id)===id;
    const name=rows.map(c=>c.title).join(' · ');
    const count=rows.reduce((n,c)=>n+c.count,0);
    const summary=rows.length>1?t(`${rows.length} 个分类 · ${count} 项`,`${rows.length} categories · Items ${count}`):t(`${count} 项`,`Items · ${count}`);
    const note=visible?t('桌面显示','Visible'):t('已隐藏','Hidden');
    const label=visible?t('隐藏窗口','Hide window'):t('显示窗口','Show window');
    return `<div class="org-window${selected?' selected':''}" data-org-window="${h(id)}" style="--org-tint:var(--org-t${index%5})">
      <button type="button" class="org-pick" data-org-cmd="select" data-org-id="${h(row.id)}" aria-pressed="${selected}" title="${h(name)}">
        <span class="org-folder">${symbol('folder')}</span>
        <span class="org-window-copy"><strong>${h(row.title)}</strong><small>${summary}</small></span>
      </button>
      <button type="button" class="org-visibility" data-org-cmd="${visible?'hide':'show'}" data-org-id="${h(row.id)}" aria-label="${h(label+' · '+name)}" title="${h(label)}" aria-pressed="${visible}">${symbol(visible?'on':'off')}<span>${note}</span></button>
    </div>`;
  }).join('');
}
function groupTabs(p) {
  const c=chosen(p);
  if(!c)return '';
  const tabs=groupsOf(p).get(c.hostId||c.id)||[];
  if(tabs.length<2)return '';
  return tabs.map(row=>`<button type="button" data-org-cmd="select" data-org-id="${h(row.id)}" aria-pressed="${row.id===c.id}" title="${h(row.title)}">${h(row.title)}</button>`).join('');
}
function organization(state) {
  const p=state.organizer,empty=!p.collections.length;
  return `<link rel="stylesheet" href="organizer.css"><section class="org-board" data-org-board data-empty="${empty}">
    <div class="org-tools"><div><h2>${t('收纳窗口','Organizer windows')}</h2>
    <p data-org-summary></p></div>
    <button type="button" class="org-action primary" data-org-cmd="new">${symbol('add')}${t('新建窗口','New window')}</button></div>
    <div class="org-empty" data-org-empty ${empty?'':'hidden'}>
      <span class="org-folder">${symbol('folder')}</span>
      <strong>${t('新建第一个收纳窗口','Create your first window')}</strong>
      <p>${t('为窗口取一个分类名，再把文件、文件夹或快捷方式拖进去。','Name the category, then drag files, folders or shortcuts into it.')}</p>
    </div>
    <form class="org-form" data-org-create ${empty?'':'hidden'}>
      <input type="text" maxlength="160" spellcheck="false" autocomplete="off" data-org-name aria-label="${t('新窗口分类名','New window category')}" placeholder="${t('输入分类名，例如工作、学习或游戏','Category name, e.g. Work or Games')}">
      <button type="button" class="org-action" data-org-cmd="cancelNew">${t('取消','Cancel')}</button>
      <button type="submit" class="org-action primary">${t('创建并显示','Create and show')}</button>
    </form>
    <div class="org-grid" data-org-grid>${groupGrid(p)}</div>
    <div class="org-tabs" role="group" aria-label="${t('当前窗口内的分类','Categories in this window')}" data-org-tabs>${groupTabs(p)}</div>
    <div class="org-chosen">
      <div class="setting-row organizer-title-row org-title"><span>${t('当前分类','Category')}</span>
        <button type="button" id="organizer-title" class="organizer-collection-name" data-organizer-title
          aria-label="${t('修改分类名称','Rename category')}" title="${t('点击或按 F2 编辑名称','Click or press F2 to rename')}">${h(p.title)}</button>
        <input type="text" class="organizer-title-input" data-organizer-title-input
           aria-label="${t('收纳名称','Collection name')}" maxlength="160" hidden>
        <button type="button" data-org-cmd="edit" aria-label="${t('重命名','Rename')}" title="${t('重命名','Rename')}">${symbol('edit')}</button>
      </div>
      <div class="org-side-actions">
        <button type="button" class="org-action" data-org-cmd="detach">${symbol('detach')}${t('独立成窗','Detach')}</button>
        <button type="button" class="org-action org-danger" data-org-cmd="remove">${symbol('trash')}<span data-org-remove-text></span></button>
      </div>
    </div>
    <div class="org-check" data-org-confirm role="group" hidden>
      <div><strong data-org-confirm-name></strong><p>${t('仅移除收纳中的引用，原文件和快捷方式会保留。','Original files and shortcuts will be kept.')}</p></div>
      <button type="button" class="org-action" data-org-cmd="cancelRemove">${t('取消','Cancel')}</button>
      <button type="button" class="org-action danger" data-org-cmd="confirmRemove">${t('确认移除','Remove')}</button>
    </div>
    <p class="org-help">${t('点选窗口设置外观。将文件、文件夹或快捷方式拖入对应窗口即可分类。','Select a window to edit its appearance. Drag files, folders or shortcuts into a window to group them.')}</p>
  </section>`;
}
function syncBoard(root,state) {
  const board=root.querySelector('[data-org-board]');
  if(!board)return;
  const p=state.organizer,c=chosen(p),groups=groupsOf(p),multi=!!c&&groups.get(c.hostId||c.id).length>1;
  const count=Array.from(groups.values()).filter(rows=>shown(p,rows[0])).length;
  const disabled=['saving','loading','unavailable'].includes(state.organizerStatus);
  const wasEmpty=board.dataset.empty==='true';
  board.dataset.empty=String(!c);
  board.querySelector('[data-org-empty]').hidden=!!c;
  board.querySelector('.org-tools').hidden=!c;
  board.querySelector('.org-chosen').hidden=!c;
  board.querySelector('.org-help').hidden=!c;
  board.querySelector('[data-org-grid]').hidden=!c;
  board.querySelector('[data-org-cmd="cancelNew"]').hidden=!c;
  const key=JSON.stringify([p.enabled,p.selectedCollectionId,p.collections]);
  if(board.dataset.sync!==key) {
    const active=board.ownerDocument.activeElement;
    const focus=board.querySelector('[data-org-grid]')?.contains(active)?active:null;
    const grid=board.querySelector('[data-org-grid]');
    const oldScroll=grid.scrollTop;
    grid.innerHTML=groupGrid(p);
    board.querySelector('[data-org-tabs]').innerHTML=groupTabs(p);
    grid.scrollTop=oldScroll;
    if(focus){
      const target=Array.from(grid.querySelectorAll('button')).find(b=>b.dataset.orgId===focus.dataset.orgId && b.className===focus.className);
      target?.focus({preventScroll:true});
    }
    if(board.dataset.selection!==(c?.id??'')) {
      const confirmation=board.querySelector('[data-org-confirm]');
      confirmation.hidden=true;
      const current=grid.querySelector('.selected');
      if(current&&grid.scrollHeight>grid.clientHeight) {
        const viewport=grid.getBoundingClientRect(),bounds=current.getBoundingClientRect();
        if(bounds.top<viewport.top)grid.scrollTop+=bounds.top-viewport.top-2;
        else if(bounds.bottom>viewport.bottom)grid.scrollTop+=bounds.bottom-viewport.bottom+2;
      }
    }
    board.dataset.sync=key;
    board.dataset.selection=c?.id??'';
  }
  board.querySelector('[data-org-summary]').textContent=t(`共 ${groups.size} 个窗口，已显示 ${count} 个`,`${count} of ${groups.size} windows visible`);
  const remove=board.querySelector('[data-org-cmd="remove"]');
  remove.hidden=!c||c.id==='default';
  board.querySelector('[data-org-remove-text]').textContent=multi?t('移除分类','Remove category'):t('移除窗口','Remove window');
  board.querySelector('[data-org-cmd="detach"]').hidden=!multi;
  for(const button of board.querySelectorAll('button[data-org-cmd], [data-org-create] button[type="submit"]')){
    const action=button.dataset.orgCmd;
    const full=(action==='new'||button.type==='submit')&&(p.collections.length>=64 || groups.size>=16);
    button.disabled=disabled||full;
    if(action==='new')button.title=full?t('窗口数量已达上限','Window limit reached'):'';
  }
  const form=board.querySelector('[data-org-create]');
  if(wasEmpty&&c&&!form.dataset.waiting)form.hidden=true;
  if(form.dataset.waiting && !disabled){
    if(state.organizerStatus!=='error'){form.reset();form.hidden=true;}
    delete form.dataset.waiting;
  }
  if(!c)form.hidden=false;
  form.querySelector('input').readOnly=disabled;
}
export function organizerPage(state,tab='settings'){
  const disabled=['loading','saving','unavailable'].includes(state.organizerStatus),p=state.organizer;
  const body=tab==='settings'?
    organization(state)+
    settingsGroup(`<div class="setting-row"><label for="organizer-material">${t('材质设置','Material')}</label>${settingsSelect('organizer-material',t('材质设置','Material'),p.material,materials(),disabled)}</div>`,t('材质','Material'))+
    glassSettingsSection('organizer')+
    settingsGroup(
    `<div class="setting-row">${settingsRange('organizer-icon-scale',t('图标大小','Icon size'),p.iconScale??70,50,120,'%',disabled,'organizer','iconScale')}</div>`+
    `<div class="setting-row">${settingsRange('organizer-icon-spacing',t('图标间距','Icon spacing'),p.iconSpacing??8,0,24,' px',disabled,'organizer','iconSpacing')}</div>`+
    `<div class="setting-row"><label>${t('图标名称','Icon names')}</label>${toggle(p.showNames??true,t('图标名称','Icon names'),'organizer-show-names',disabled)}</div>`,t('图标','Icons'))+
    settingsReset('organizer-reset',disabled,{currentStyle:true}):
    `<div class="settings-details"><h3>${t('分类收纳','Organize by category')}</h3>
      <p>${t('新建窗口时填写分类名。例如将应用快捷方式拖到「常用软件」，把文档拖到「工作」。各窗口可以同时显示，也可分别隐藏。','Name each window by category, then drag in shortcuts, files or folders. Show several windows together or hide them individually.')}</p>
      <p>${t('多个分类放在同一个窗口时，点选分类后可将其独立成窗。点击分类名即可重命名。','If a window holds multiple tabs, select one and choose Detach. Click the category name to rename it.')}</p>
      <p>${t('按住 Shift，把窗口标题拖到另一个窗口标题上，就能把两个窗口合并为标签。直接拖动标题只移动窗口。','Hold Shift while dragging one window title onto another to merge them as tabs. Drag without Shift to move a window.')}</p>
      <p>${t('每个窗口可单独设置材质、图标大小和间距。默认图标大小为 70%。','Each window has separate material, icon size and spacing settings. Icon size starts at 70%.')}</p>
      <p>${t('拖动图标可以排序，双击即可打开。右键点击窗口空白处，在「显示方式」里选择折叠或展开、列表或图标布局。','Drag icons to reorder and double-click to open. Right-click an empty area for collapse, expand, list or icon view.')}</p>
      <p>${t('右键图标可打开 Windows 文件菜单。选中图标按 Delete 键，可将它移出收纳并保留原文件。移除窗口也不会删除原文件。','Right-click for the Windows file menu. Press Delete on a selected icon to remove it from the organizer. Removing a window also keeps the original files.')}</p>
    </div>`;
  return settingsFrame({title:t('图标收纳','Icon organizer'),tab,body,status:organizerStatus(state),error:state.organizerStatus==='error',scope:'organizer',
    backLabel:t('返回桌面美化','Back to desktop styles'),navigationPages:[['settings',t('窗口管理','Windows'),'launchpad'],['details',t('使用说明','Help'),'details']],pageTitle:tab==='settings'?t('窗口管理','Manage windows'):t('使用说明','Help')});
}
const titleEdits=new WeakMap();
const canEditTitle=state=>!['loading','saving','unavailable'].includes(state.organizerStatus) && !!state.organizer.selectedCollectionId;

function closeTitleEditor(input,restoreFocus=false) {
  titleEdits.delete(input);
  const label=input.previousElementSibling;
  label.hidden=false;
  input.hidden=true;
  if(restoreFocus)label.focus();
}

export function mountOrganizerTitleEditor(root,{getState,save,windowCommand=()=>{}}) {
  const begin=label=>{
    const state=getState();
    if(!canEditTitle(state)||label.hidden)return;
    const input=label.nextElementSibling;
    const {selectedCollectionId,title}=state.organizer;
    titleEdits.set(input,{selectedCollectionId,title});
    input.value=title;
    input.setCustomValidity('');
    input.hidden=false;
    label.hidden=true;
    input.focus();
    input.select();
  };
  const end=(input,{commit,restoreFocus})=>{
    const edit=titleEdits.get(input);
    if(!edit)return;
    const state=getState(),name=input.value.trim();
    if(commit && [...name].length>80 && restoreFocus) {
      input.setCustomValidity(t('名称不能超过 80 个字符','The name must be 80 characters or fewer'));
      input.reportValidity();
      return;
    }
    closeTitleEditor(input,restoreFocus);
    if(commit && name && [...name].length<=80 && name!==edit.title && canEditTitle(state) &&
      state.organizer.selectedCollectionId===edit.selectedCollectionId && state.organizer.title===edit.title)
      save(edit.selectedCollectionId,name);
  };
  const dblclick=event=>{
    const label=event.target.closest?.('[data-organizer-title]');
    if(label && event.button===0)begin(label);
  };
  const submit=event=>{
    const form=event.target;
    if(!form.matches?.('[data-org-create]'))return;
    event.preventDefault();
    const input=form.querySelector('[data-org-name]'),title=input.value.trim();
    if(!title||[...title].length>80||/[\u0000-\u001f\u007f\uD800-\uDFFF]/u.test(title)) {
      input.setCustomValidity(t('请输入 1 到 80 个字符的分类名','Enter a category name of 1–80 characters.'));
      input.reportValidity();return;
    }
    if(['saving','loading','unavailable'].includes(getState().organizerStatus))return;
    form.dataset.waiting='true';
    windowCommand('create',{title});
  };
  const boardAction=button=>{
    if(button.disabled)return;
    const board=button.closest('[data-org-board]');if(!board)return;
    const form=board.querySelector('[data-org-create]');
    const confirm=board.querySelector('[data-org-confirm]');
    const p=getState().organizer,c=chosen(p);
    const action=button.dataset.orgCmd;
    if(!c)return;
    switch(action){
      case 'new':
        confirm.hidden=true;form.hidden=false;form.querySelector('input').focus();break;
      case 'cancelNew':
        form.hidden=true;form.reset();form.querySelector('input').setCustomValidity('');
        board.querySelector('[data-org-cmd="new"]').focus();break;
      case 'edit':{
        const field=board.querySelector('[data-organizer-title-input]');
        if(field.hidden)begin(board.querySelector('[data-organizer-title]'));
        break;
      }
      case 'remove':
        if(c.id==='default')return;
        form.hidden=true;confirm.hidden=false;confirm.dataset.id=c.id;
        confirm.querySelector('[data-org-confirm-name]').textContent=t('移除「','Remove “')+c.title+t('」？','”?');
        confirm.querySelector('[data-org-cmd="cancelRemove"]').focus();break;
      case 'cancelRemove':
        confirm.hidden=true;board.querySelector('[data-org-cmd="remove"]').focus();break;
      case 'confirmRemove':
        if(confirm.hidden||confirm.dataset.id!==c.id||c.id==='default')return;
        confirm.hidden=true;windowCommand('remove',{id:c.id});break;
      case 'detach':
        confirm.hidden=true;windowCommand('detach',{id:c.id});break;
      case 'show':case 'hide':case 'select':
        confirm.hidden=true;
        if(action==='select'&&button.dataset.orgId===c.id)return;
        windowCommand(action,{id:button.dataset.orgId});break;
    }
  };
  const click=event=>{
    const button=event.target.closest?.("[data-org-cmd]");if(button){boardAction(button);return;}
    const label=event.target.closest?.('[data-organizer-title]');
    if(label&&!label.hidden)begin(label);
  };
  const keydown=event=>{
    if(event.isComposing||event.keyCode===229)return;
    if(event.key==='Escape' && event.target.closest?.('[data-org-board]')&&!titleEdits.has(event.target)){
      const board=event.target.closest('[data-org-board]');
      for(const name of ['cancelNew','cancelRemove']){
        const cancel=board.querySelector('[data-org-cmd="'+name+'"]');
        if(cancel&&!cancel.hidden&&!cancel.parentElement.hidden){event.preventDefault();cancel.click();return;}
      }
    }
    if(event.target.matches?.('[data-organizer-title-input]') && ['Enter','Escape'].includes(event.key)) {
      event.preventDefault();
      end(event.target,{commit:event.key==='Enter',restoreFocus:true});
    } else if(event.target.matches?.('[data-organizer-title]') && event.key==='F2') {
      event.preventDefault();
      begin(event.target);
    }
  };
  const focusout=event=>{
    if(titleEdits.has(event.target))end(event.target,{commit:true,restoreFocus:false});
  };
  const input=event=>{
    if(titleEdits.has(event.target)||event.target.matches?.('[data-org-name]'))event.target.setCustomValidity('');
  };
  const handlers={dblclick,click,keydown,focusout,input,submit};
  for(const [event,handler] of Object.entries(handlers))root.addEventListener(event,handler);
  return ()=>{for(const [event,handler] of Object.entries(handlers))root.removeEventListener(event,handler);};
}

export function syncOrganizerControls(root,state){
  const disabled=['loading','saving','unavailable'].includes(state.organizerStatus);
  syncBoard(root,state);
  root.querySelectorAll('[data-action="organizer-toggle"]').forEach(button=>{
    const enabled=organizerDisplayedEnabled(state);
    button.classList.toggle('checked',enabled);button.setAttribute('aria-checked',String(enabled));button.disabled=disabled;
    button.setAttribute('aria-busy',String(disabled));
    button.title=disabled?organizerStatus(state):'';
  });
  root.querySelectorAll('[data-organizer-pending]').forEach(label=>{
    label.textContent=disabled?organizerStatus(state):'';label.hidden=!disabled;
  });
  syncSettingsSelect(root,'organizer-material',state.organizer.material,materials(),disabled);
  const title=root.querySelector('[data-organizer-title]');
  if(title) {
    if(title.textContent!==state.organizer.title)title.textContent=state.organizer.title;
    const input=title.nextElementSibling,editing=input&&titleEdits.get(input);
    const editable=canEditTitle(state);
    if(editing && (!editable || editing.selectedCollectionId!==state.organizer.selectedCollectionId ||
      editing.title!==state.organizer.title))closeTitleEditor(input);
    syncSettingsControlBusy(title,!editable);
  }
  syncSettingsRange(root,'organizer-icon-scale',state.organizer.iconScale??70,50,120,'%',disabled);
  syncSettingsRange(root,'organizer-icon-spacing',state.organizer.iconSpacing??8,0,24,' px',disabled);
  root.querySelectorAll('[data-action="organizer-show-names"]').forEach(button=>{
    const enabled=state.organizer.showNames??true;
    button.classList.toggle('checked',enabled);button.setAttribute('aria-checked',String(enabled));button.disabled=disabled;
  });
  const reset=root.querySelector('[data-action="organizer-reset"]');if(reset)reset.disabled=disabled;
  const status=root.querySelector('[data-settings-scope="organizer"] .status');
  if(status){status.textContent=organizerStatus(state);status.hidden=!status.textContent;status.setAttribute('role',state.organizerStatus==='error'?'alert':'status');status.classList.toggle('error',state.organizerStatus==='error');}
}
