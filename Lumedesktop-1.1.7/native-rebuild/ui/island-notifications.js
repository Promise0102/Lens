import {escapeHTML as h} from './dom.js';
import {t} from './localization.js';
import {syncSettingsControlBusy,syncSettingsPending} from './settings-frame.js';
import {defaultIslandNotificationPreferences,validIslandNotificationValue} from './island-notifications-protocol.js';

const careEnabled=p=>p.waterEnabled||p.standEnabled||p.sleepEnabled||p.offWorkEnabled;
const weatherEnabled=p=>p.weatherSevere||p.weatherRain||p.weatherTemperatureDrop;
const limits={waterIntervalMinutes:[15,240],waterGoal:[1,20],standIntervalMinutes:[15,240],sleepLeadMinutes:[0,120],temperatureDropDegrees:[1,15]};
const preferenceOf=state=>({...defaultIslandNotificationPreferences(),...state.islandNotifications?.preferences});
const busy=state=>['loading','saving','unavailable'].includes(state.islandNotificationsStatus);
const svg=body=>'<svg viewBox="0 0 24 24" fill="none" aria-hidden="true">'+body+'</svg>';
const icons={
  lock:svg('<rect x="6" y="10" width="12" height="10" rx="2.5"/><path d="M8.5 10V7a3.5 3.5 0 0 1 7 0v3m-3.5 4v2"/>'),
  bell:svg('<path d="M5 17h14l-2-3V9a5 5 0 0 0-10 0v5l-2 3Zm5 3h4"/>'),
  update:svg('<path d="M19 8a8 8 0 0 0-13-2L3 9m0-5v5h5m-3 7a8 8 0 0 0 13 2l3-3m0 5v-5h-5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>'),
};
const chevron='<svg viewBox="0 0 16 16" aria-hidden="true"><path d="m6 3 5 5-5 5"/></svg>';
const icon=name=>'<span class="in-icon in-icon--'+name+'" aria-hidden="true">'+(name==='update'?icons.update:'<img src="assets/notifications/'+name+'.png" alt="" width="40" height="40">')+'</span>';
const disabledAttr=value=>value?' disabled':'';
function switchControl(key,label,p,disabled=false,small=false,help=""){
  return '<button type="button" class="switch in-switch'+(small?' in-switch--small switch--compact':'')+(p[key]?' checked':'')+'" role="switch" aria-label="'+h(label)+'" aria-checked="'+!!p[key]+'" data-island-notification-key="'+key+'"'+(help?' aria-describedby="'+help+'"':'')+disabledAttr(disabled)+'><span></span></button>';
}
function moduleHead(title,subtitle){
  return '<header class="in-module__head"><div><h2>'+title+'</h2><p>'+subtitle+'</p></div></header>';
}
function numberField(key,label,unit,p){
  const [min,max]=limits[key];
  return '<label class="in-field"><span>'+label+'</span><span class="in-field__input"><input type="number" min="'+min+'" max="'+max+'" step="1" value="'+h(p[key])+'" inputmode="numeric" data-island-notification-key="'+key+'" aria-label="'+h(label)+'"><span>'+unit+'</span></span></label>';
}
function timeField(key,label,p){
  return '<label class="in-field"><span>'+h(label)+'</span><input class="in-time" type="time" value="'+h(p[key])+'" data-island-notification-key="'+key+'" aria-label="'+h(label)+'"></label>';
}
function offWorkStyleField(p){
  const label=t('提醒样式','Reminder style');
  return '<label class="in-field"><span>'+label+'</span><select class="in-time" data-island-notification-key="offWorkStyle" aria-label="'+label+'">'+
    [['default',t('默认样式','Default style')],['squidward',t('章鱼哥','Squidward')]].map(([value,name])=>'<option value="'+value+'"'+(p.offWorkStyle===value?' selected':'')+'>'+name+'</option>').join('')+'</select></label>';
}
const editPanel=(id,body)=>'<div class="in-editor" id="island-notification-editor-'+id+'" data-island-notification-panel="'+id+'" hidden>'+body+'</div>';
function summary(p,id){
  if(id==='water')return p.waterIntervalMinutes+' '+t('分钟','min')+' · '+p.waterGoal+' '+t('杯 / 天','cups / day');
  if(id==='stand')return p.standIntervalMinutes+' '+t('分钟','min');
  if(id==='sleep')return p.sleepTime+' · '+t('提前 ','')+p.sleepLeadMinutes+' '+t('分钟','min before');
  if(id==='off-work')return p.offWorkTime;
  return p.temperatureDropDegrees+'°C';
}
function inactiveKey(key,p,state){
  if(key==='wechatSummaries')return !p.wechatSummaries&&(!p.messagesWeChat||!p.messagePreview||state?.islandNotifications?.runtime?.islandEnabled!==true||state.islandNotifications.runtime.summaryAvailable===false);
  if(['waterIntervalMinutes','waterGoal'].includes(key))return !p.waterEnabled;
  if(key==='standIntervalMinutes')return !p.standEnabled;
  if(['sleepTime','sleepLeadMinutes'].includes(key))return !p.sleepEnabled;
  if(key==='offWorkTime'||key==='offWorkStyle')return !p.offWorkEnabled;
  if(key==='temperatureDropDegrees')return !p.weatherTemperatureDrop;
  return false;
}
function row({id,key,label,hint,p,disabled,editor=''}){
  const inactive=disabled;
  const help=key==='messagePreview'?'island-preview-help':key==='wechatSummaries'?'island-summary-help':'';
  const value=editor?'<button type="button" class="in-value" data-island-notification-editor="'+id+'" aria-label="'+h(t('设置','Configure')+' '+label)+'" aria-expanded="false" aria-controls="island-notification-editor-'+id+'"'+disabledAttr(inactive||!p[key])+'><span data-island-notification-summary="'+id+'">'+h(summary(p,id))+'</span>'+chevron+'</button>':
    id==='update'?'<span class="in-value">'+t('每 6 小时','Every 6 hours')+'</span>':'';
  return '<div class="in-row-shell" data-island-notification-row="'+key+'"><div class="in-row">'+icon(id)+'<div class="in-row__text"><span class="in-row__label">'+label+'</span>'+(help?'<small id="'+help+'">'+h(hint)+'</small>':'')+'</div><div class="in-row__controls">'+value+switchControl(key,label,p,inactive,true,help)+'</div></div>'+editor+'</div>';
}
function summaryConfirmation(){
  return '<div class="in-connection" data-summary-prompt role="group" aria-labelledby="island-summary-question" aria-describedby="island-summary-detail" hidden>'+
    '<span class="in-connection__symbol">'+icons.lock+'</span><div>'+
    '<strong class="in-row__label" id="island-summary-question">'+t('允许读取微信新消息摘要吗？','Allow new WeChat summaries?')+'</strong>'+
    '<p id="island-summary-detail">'+t('Lens 仅读取微信会话列表顶部刚出现、可见且可访问的未读摘要。不会打开会话或读取聊天记录。摘要只保留在本次运行的内存中，不写入磁盘。隐藏或无法读取时，仍使用原有通知。','Lens reads only newly visible, accessible unread previews at the top of the WeChat conversation list. It does not open conversations or read chat history. Previews stay in memory for this session only. Hidden or unavailable previews fall back to regular alerts.')+'</p>'+
    '<div class="in-row__controls"><button type="button" class="in-value" data-summary-answer="cancel">'+t('取消','Cancel')+'</button>'+
    '<button type="button" class="in-access" data-summary-answer="allow">'+t('允许并开启','Allow and enable')+'</button></div></div></div>';
}
function summaryHint(state,p){
  if(state.islandNotifications?.runtime?.islandEnabled!==true)return t('灵动岛关闭时暂停读取。','Paused while the island is off.');
  if(!p.messagesWeChat||!p.messagePreview)return t('请先开启微信通知和显示消息正文。','Enable WeChat notifications and message text first.');
  if(state.islandNotifications.runtime.summaryAvailable===false)return t('Windows 通知访问暂不可用，微信摘要已暂停。仍可接收应用提供的提醒。','Windows notification access is unavailable. Summaries are paused. App alerts can still appear.');
  return t('仅读取会话列表顶部新出现的可见未读摘要。无法读取时沿用通知。','Only newly visible unread summaries at the top of the list. Falls back to notifications when unavailable.');
}
function noticeStatus(state){
  const status=state.islandNotificationsStatus;
  if(status==='loading')return t('正在读取通知设置…','Loading notification settings…');
  if(status==='saving')return '';
  if(status==='unavailable')return t('桌面宿主未连接，设置暂不可保存','Desktop host is disconnected. Settings cannot be saved.');
  if(state.islandNotifications?.error==='load'||state.islandNotifications?.loaded==='failed')return t('通知设置读取失败，请重试；不会自动开启提醒','Notification settings could not be loaded. Reminders will not be enabled automatically.');
  if(status==='error'||state.islandNotifications?.error)return t('设置未保存，请重试；原有配置已保留','Settings could not be saved. Your previous preferences were kept.');
  return '';
}
function connection(state){
  const p=preferenceOf(state),r=state.islandNotifications?.runtime;
  if(!r)return {tag:t('待接入','Not connected'),text:t('等待桌面宿主提供通知状态。','Waiting for notification status from the desktop host.')};
  if(!r.islandEnabled)return {tag:t('已暂停','Paused'),text:t('开启灵动岛后，再接收已选择的消息提醒。','Turn on the island to receive alerts from the selected apps.')};
  if(!p.messagesQQ&&!p.messagesWeChat)return {tag:t('选择应用','Choose an app'),text:t('选择 QQ 或微信后开始接入。','Select QQ or WeChat to connect alerts.')};
  const qq=p.messagesQQ&&['attention','connected'].includes(r.qq);
  const wechat=p.messagesWeChat&&r.wechat==='listening';
  const qqConnecting=['access-required','requesting','disabled'].includes(r.qq);
  const wechatConnecting=['starting','disabled'].includes(r.wechat);
  if(qq||wechat){
    const partial=(p.messagesQQ&&!qq)||(p.messagesWeChat&&!wechat);
    const tag=partial?t('部分已连接','Partly connected'):t('接收已开启','Listening');
    const other=partial?(qq?
      (wechatConnecting?t('微信正在连接。','Connecting to WeChat.'):t('微信暂不可用。','WeChat is unavailable.')):
      (qqConnecting?t('QQ 正在连接。','Connecting to QQ.'):t('QQ 暂不可用。','QQ is unavailable.'))):'';
    const active=qq&&wechat?t('微信和 QQ ','WeChat and QQ'):wechat?t('微信','WeChat'):t('QQ ','QQ');
    const line=p.messagePreview?
      t(active+'通知提供正文时，灵动岛会完整显示收到的文字。','The island shows all text included in notifications from '+active+'.'):
      t(active+'有新消息时只显示提醒。','New messages from '+active+' appear as alerts without text.');
    return {tag,text:line+(other?' '+other:'')};
  }
  if((p.messagesQQ&&qqConnecting)||(p.messagesWeChat&&wechatConnecting))
    return {tag:t('正在连接','Connecting'),text:t('正在连接所选应用的消息通知。','Connecting to notifications from the selected apps.')};
  if(p.messagesQQ&&p.messagesWeChat)return {tag:t('暂不可用','Unavailable'),text:t('暂时无法接收微信和 QQ 通知。','WeChat and QQ notifications are temporarily unavailable.')};
  if(p.messagesQQ)return {tag:t('QQ 暂不可用','QQ unavailable'),text:t('暂时无法接收 QQ 消息提醒。','QQ notifications are temporarily unavailable.')};
  return {tag:t('微信暂不可用','WeChat unavailable'),text:t('暂时无法接收微信消息提醒。','WeChat notifications are temporarily unavailable.')};
}
function previewExample(p){
  return p.messagePreview?t('会议改到明天下午三点。','The meeting is now at 3 PM tomorrow.'):
    t('有一条新消息','You have a new message');
}
function syncConnection(page,state){
  const info=connection(state),r=state.islandNotifications?.runtime,p=preferenceOf(state);
  page.querySelector('[data-island-notification-connection-tag]').textContent=info.tag;
  page.querySelector('[data-island-notification-connection-text]').textContent=info.text;
  page.querySelector('[data-message-example]').textContent=previewExample(p);
  const subtitles=page.querySelectorAll('.in-module__head p');
  if(r){
    subtitles[0].textContent=careEnabled(p)&&r.care==='island-off'?t('开启灵动岛后开始提醒','Turn on the island to start reminders'):t('让专注的日常，也有适时的休息','Small pauses for a more comfortable day');
    subtitles[1].textContent=weatherEnabled(p)?(r.weather==='island-off'?t('开启灵动岛后开始提醒','Turn on the island to start reminders'):r.weather==='waiting'?t('等待所选城市的最新天气','Waiting for fresh weather for your selected city'):t('根据所选城市的天气变化提醒','Alerts for weather changes in your selected city')):t('天气有变化，出门更从容','Stay a step ahead of changing weather');
  }
}
export function islandNotificationsPage(state){
  const p=preferenceOf(state),disabled=busy(state);
  const waterEditor=editPanel('water',numberField('waterIntervalMinutes',t('提醒间隔','Reminder interval'),t('分钟','min'),p)+numberField('waterGoal',t('每日目标','Daily goal'),t('杯','cups'),p));
  const standEditor=editPanel('stand',numberField('standIntervalMinutes',t('提醒间隔','Reminder interval'),t('分钟','min'),p));
  const sleepEditor=editPanel('sleep',timeField('sleepTime',t('就寝时间','Bedtime'),p)+numberField('sleepLeadMinutes',t('提前提醒','Remind before'),t('分钟','min'),p));
  const offWorkEditor=editPanel('off-work',timeField('offWorkTime',t('下班时间','End-of-work time'),p)+offWorkStyleField(p));
  const temperatureEditor=editPanel('temperature',numberField('temperatureDropDegrees',t('降温幅度','Temperature drop'),t('°C','°C'),p));
  const status=noticeStatus(state);
  return [
    '<div class="island-notifications" data-island-notifications>',
    '<header class="in-page-head"><div><h1 class="settings-component-title">'+t('实时通知','Notifications')+'</h1></div></header>',
    '<div class="in-layout"><div class="in-column">',
    '<section class="in-module" data-island-notification-group="care" aria-label="'+t('日常关怀','Daily care')+'">',
    moduleHead(t('日常关怀','Daily care'),''),
    '<div class="in-card">',
    row({id:'water',key:'waterEnabled',label:t('喝水','Drink water'),hint:t('忙碌时，也记得补充水分','Make time to stay hydrated'),group:'care',p,disabled,editor:waterEditor}),
    row({id:'stand',key:'standEnabled',label:t('久坐','Take a break'),hint:t('起身走走，舒展一下','Stand up and stretch for a moment'),group:'care',p,disabled,editor:standEditor}),
    row({id:'sleep',key:'sleepEnabled',label:t('睡眠','Bedtime'),hint:t('留一点时间，慢慢结束一天','A gentle reminder to wind down'),group:'care',p,disabled,editor:sleepEditor}),
    row({id:'off-work',key:'offWorkEnabled',label:t('下班','End of work'),hint:t('到点收尾，安心下班','Wrap up and enjoy your evening'),group:'care',p,disabled,editor:offWorkEditor}),
    '</div></section>',
    '<section class="in-module" data-island-notification-group="weather" aria-label="'+t('天气','Weather')+'">',
    moduleHead(t('天气','Weather'),''),
    '<div class="in-card">',
    row({id:'severe',key:'weatherSevere',label:t('恶劣天气','Severe weather'),hint:t('留意较强降水、降雪和雷雨','Watch for heavy rain, snow and thunderstorms'),group:'weather',p,disabled}),
    row({id:'rain',key:'weatherRain',label:t('降雨','Rain'),hint:t('下雨前，提醒带伞','Remember an umbrella before it rains'),group:'weather',p,disabled}),
    row({id:'temperature',key:'weatherTemperatureDrop',label:t('降温','Temperature drop'),hint:t('气温下降，记得添衣','A little notice when the weather cools'),group:'weather',p,disabled,editor:temperatureEditor}),
    '</div></section></div>',
    '<section class="in-module in-module--messages" data-island-notification-group="messages" aria-label="'+t('消息通知','Messages')+'">',
    moduleHead(t('消息通知','Messages'),t('微信和 QQ 可分别开启。','Choose WeChat, QQ or both.')),
    '<div class="in-card">',
    row({id:'qq',key:'messagesQQ',label:t('QQ 通知','QQ notifications'),hint:t('接收 QQ 消息提醒','Receive QQ message alerts'),group:'messages',p,disabled}),
    row({id:'wechat',key:'messagesWeChat',label:t('微信通知','WeChat notifications'),hint:t('接收微信消息提醒','Receive WeChat message alerts'),group:'messages',p,disabled}),
    row({id:'preview',key:'messagePreview',label:t('显示消息正文','Show message text'),hint:t('若系统或应用未提供正文，仅提示收到新消息。','Without text from Windows or the app, only a new message alert appears.'),group:'messages',p,disabled}),
    row({id:'wechat',key:'wechatSummaries',label:t('微信未读摘要','WeChat unread summaries'),hint:summaryHint(state,p),group:'messages',p,
      disabled:disabled||inactiveKey('wechatSummaries',p,state)}),
    summaryConfirmation(),
    '<div class="in-connection"><span class="in-connection__symbol">'+icons.bell+'</span><div><div class="in-connection__heading"><span>'+t('消息状态','Message status')+'</span><span class="in-state-tag" data-island-notification-connection-tag>'+h(connection(state).tag)+'</span></div><p data-island-notification-connection-text role="status">'+h(connection(state).text)+'</p><p data-island-notification-retention>'+t('退出 Lens 后，历史记录中的消息正文会清除。磁盘只保存来源和时间。','Message text is cleared from history when Lens exits. Only the source and time are saved to disk.')+'</p></div></div></div>',
    '<div class="in-preview" aria-label="'+t('通知样式示例','Notification appearance example')+'"><div class="in-preview__label"><span>'+t('在灵动岛上','On your island')+'</span><span>'+t('样式预览','Appearance preview')+'</span></div><div class="in-preview__stage"><div class="in-preview__pill"><span class="in-preview__app">'+icons.bell+'</span><div><strong data-message-example>'+h(previewExample(p))+'</strong><span>'+t('消息通知示例','Sample notification')+'</span></div><span class="in-preview__dot"></span></div></div></div></section>',
    '</div>',
    '<p class="in-status'+(state.islandNotificationsStatus==='error'?' is-error':'')+'" data-island-notification-status role="status" aria-live="polite"'+(status?'':' hidden')+'>'+h(status)+'</p></div>',
  ].join('');
}
export function syncIslandNotifications(root,state){
  const page=root.querySelector('[data-island-notifications]');if(!page)return;
  syncSettingsPending(page,state.islandNotificationsStatus==='saving');
  const p=preferenceOf(state),saving=busy(state);
  page.querySelectorAll('[data-island-notification-key]').forEach(control=>{
    const key=control.dataset.islandNotificationKey,inactive=saving||inactiveKey(key,p,state);
    if(control.getAttribute('role')==='switch'){control.setAttribute('aria-checked',String(!!p[key]));control.classList.toggle('checked',!!p[key]);}
    else {
      const pending=control.hasAttribute('data-notification-submitted');
      const editing=control.ownerDocument.activeElement===control&&control.hasAttribute('data-notification-editing');
      if(pending&&state.islandNotificationsStatus!=='saving'){
        control.removeAttribute('data-notification-submitted');control.removeAttribute('data-notification-editing');control.value=String(p[key]);
      } else if(!editing&&!pending)control.value=String(p[key]);
    }
    syncSettingsControlBusy(control,inactive);
  });
  const summaryHelp=page.querySelector('#island-summary-help');
  if(summaryHelp)summaryHelp.textContent=summaryHint(state,p);
  const question=page.querySelector('[data-summary-prompt]');
  if(question&&(saving||p.wechatSummaries||inactiveKey('wechatSummaries',p,state)))question.hidden=true;
  page.querySelectorAll('[data-island-notification-summary]').forEach(label=>{label.textContent=summary(p,label.dataset.islandNotificationSummary);});
  page.querySelectorAll('[data-island-notification-editor]').forEach(button=>{
    const key={water:'waterIntervalMinutes',stand:'standIntervalMinutes',sleep:'sleepTime','off-work':'offWorkTime',temperature:'temperatureDropDegrees'}[button.dataset.islandNotificationEditor];
    syncSettingsControlBusy(button,saving||inactiveKey(key,p));
    if(inactiveKey(key,p)){button.setAttribute('aria-expanded','false');const panel=page.querySelector('[data-island-notification-panel="'+button.dataset.islandNotificationEditor+'"]');if(panel)panel.hidden=true;}
  });
  const status=page.querySelector('[data-island-notification-status]'),text=noticeStatus(state);
  status.textContent=text;status.hidden=!text;status.classList.toggle('is-error',state.islandNotificationsStatus==='error');
  syncConnection(page,state);
}
export function mountIslandNotifications(root,{getState,send}){
  const enabledControl=control=>control&&!control.disabled&&control.getAttribute('aria-disabled')!=='true'&&!busy(getState());
  const submit=(key,value)=>{
    const state=getState(),p=preferenceOf(state);
    if(busy(state)||!validIslandNotificationValue(key,value)||inactiveKey(key,p,state)||p[key]===value)return false;
    send({version:1,scope:'island-notifications',action:'set',key,value});
    return true;
  };
  const click=event=>{
    const choice=event.target.closest('[data-summary-answer]');
    if(choice&&root.contains(choice)){
      const prompt=choice.closest('[data-summary-prompt]');
      if(!prompt||prompt.hidden||!enabledControl(choice))return;
      prompt.hidden=true;
      root.querySelector('[data-island-notification-key="wechatSummaries"]')?.focus();
      if(choice.dataset.summaryAnswer==='allow')submit('wechatSummaries',true);
      return;
    }
    const editor=event.target.closest('[data-island-notification-editor]');
    if(editor&&root.contains(editor)&&enabledControl(editor)){
      const panel=root.querySelector('[data-island-notification-panel="'+editor.dataset.islandNotificationEditor+'"]');
      const opening=panel.hidden;panel.hidden=!opening;editor.setAttribute('aria-expanded',String(opening));if(opening)(panel.querySelector('[data-settings-choice-trigger]')||panel.querySelector('input'))?.focus();return;
    }
    const control=event.target.closest('[data-island-notification-key][role="switch"]');
    if(control&&root.contains(control)&&enabledControl(control)){
      const state=getState(),p=preferenceOf(state),key=control.dataset.islandNotificationKey;
      if(key==='wechatSummaries'&&!p.wechatSummaries){
        const prompt=root.querySelector('[data-summary-prompt]');
        if(!prompt||inactiveKey(key,p,state))return;
        prompt.hidden=!prompt.hidden;
        if(!prompt.hidden)prompt.querySelector('[data-summary-answer="cancel"]')?.focus();
        return;
      }
      submit(key,!p[key]);
    }
  };
  const change=event=>{
    const control=event.target.closest('input[data-island-notification-key],select[data-island-notification-key]');
    if(!control||!root.contains(control)||!enabledControl(control))return;
    const key=control.dataset.islandNotificationKey,value=limits[key]?Number(control.value):control.value;
    control.removeAttribute('data-notification-editing');
    if(!control.value.trim()||!validIslandNotificationValue(key,value)){control.value=String(preferenceOf(getState())[key]);return;}
    control.setAttribute('data-notification-submitted','');
    if(!submit(key,value))control.removeAttribute('data-notification-submitted');
  };
  const input=event=>{
    const control=event.target.closest('input[data-island-notification-key]');
    if(control&&root.contains(control)&&enabledControl(control))control.setAttribute('data-notification-editing','');
  };
  const keydown=event=>{
    if(event.key!=='Escape')return;
    const prompt=root.querySelector('[data-summary-prompt]');
    if(prompt&&!prompt.hidden){
      prompt.hidden=true;
      root.querySelector('[data-island-notification-key="wechatSummaries"]')?.focus();
      event.preventDefault();event.stopPropagation();return;
    }
    const panel=event.target.closest('[data-island-notification-panel]');if(!panel||!root.contains(panel))return;
    panel.hidden=true;const button=root.querySelector('[data-island-notification-editor="'+panel.dataset.islandNotificationPanel+'"]');button?.setAttribute('aria-expanded','false');button?.focus();event.preventDefault();
  };
  root.addEventListener('click',click);root.addEventListener('input',input);root.addEventListener('change',change);root.addEventListener('keydown',keydown);
  syncIslandNotifications(root,getState());
  return ()=>{root.removeEventListener('click',click);root.removeEventListener('input',input);root.removeEventListener('change',change);root.removeEventListener('keydown',keydown);};
}
