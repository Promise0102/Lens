const valid=n=>Number.isInteger(n)&&n>=0&&n<=100;

// Only the integer goes over the bridge. The preview reuses the image already
// decoded by desktop-background.js; it never needs the file path or a copy.
export function mountHomeBackdrop(field,bridge) {
  const app=field.ownerDocument.querySelector('#app');
  const slider=field.querySelector('#home-transparency');
  const number=field.querySelector('#home-transparency-number');
  const reset=field.querySelector('[data-home-reset]');
  const retry=field.querySelector('[data-home-retry]');
  const status=field.querySelector('[role="status"]');
  let confirmed=null, desired=0, draft=null, inFlight=null, timer=0, keys=0;
  let labels={},error='',disposed=false;
  function message(value) {
    error=value;
    status.hidden=!error;
    retry.hidden=error!=='backdropOffline';
    status.querySelector('span').textContent=labels[error]||'';
  }
  function paint(value,keepNumber=false) {
    field.style.setProperty('--home-preview-opacity',String((100-value)/100));
    slider.style.setProperty('--range-progress',value+'%');
    slider.setAttribute('aria-valuetext',value+'%');
    slider.value=String(value);
    if(!keepNumber)number.value=String(value);
    slider.disabled=number.disabled=confirmed===null;
    reset.disabled=confirmed===null||value===0;
  }
  function show() {
    app?.style.setProperty('--home-transparency',desired+'%');
    app?.classList.toggle('home-solid',desired===100);
    if(draft===null)paint(desired);
  }
  function fail() {
    inFlight=null;draft=null;desired=confirmed??0;
    clearTimeout(timer);clearTimeout(keys);keys=0;
    show();message('backdropOffline');
  }
  function send(action,fields) {
    if(inFlight||disposed)return;
    inFlight={action,...fields};
    timer=setTimeout(fail,4500);
    try {
      if(!bridge?.localFeature?.('homeBackdrop',action,fields))fail();
    } catch { fail(); }
  }
  function flush() {
    clearTimeout(keys);keys=0;
    if(confirmed!==null&&desired!==confirmed)send('set',{value:desired});
  }
  function commit(value) {
    draft=null;
    if(confirmed===null||!valid(value)){paint(desired);return;}
    desired=value;message('');show();
    if(!keys)flush();
  }
  function input(e) {
    const value=e.target.valueAsNumber;
    if(confirmed===null||!valid(value))return;
    draft=value;paint(value,e.target===number);
  }
  function change(e) {commit(e.target.valueAsNumber);}
  function key(e) {
    if(e.key==='Escape'){
      e.preventDefault();draft=null;paint(desired);
    }else if(e.target===number&&e.key==='Enter'){
      e.preventDefault();change(e);
    }else if(['ArrowLeft','ArrowRight','ArrowUp','ArrowDown','PageUp','PageDown','Home','End'].includes(e.key)){
      clearTimeout(keys);keys=setTimeout(flush,220);
    }
  }
  function leave() {
    if(draft!==null||number.valueAsNumber!==desired){draft=null;paint(desired);}
    if(keys)flush();
  }
  function receive(data) {
    if(disposed||!valid(data.transparency))return;
    const sent=inFlight;
    clearTimeout(timer);inFlight=null;
    confirmed=data.transparency;
    // Preserve the latest drag when a prior save reply arrives mid-edit.
    const queued=sent?.action==='set'&&desired!==sent.value;
    if(!queued)desired=confirmed;
    message(data.error?'backdropSave':'');show();
    if(queued&&!keys)flush();
  }
  const restore=()=>{clearTimeout(keys);keys=0;commit(0);};
  const reload=()=>{message('');send('snapshot',{});};
  const listeners={input,change,keydown:key,focusout:leave};
  for(const control of [slider,number])
    for(const [type,handler] of Object.entries(listeners))control.addEventListener(type,handler);
  reset.addEventListener('click',restore);
  retry.addEventListener('click',reload);
  paint(0);
  return {
    request(){if(confirmed===null)reload();},
    receive,leave,
    translate(next) {
      labels=next;number.setAttribute('aria-label',next.backdrop+' (%)');message(error);
    },
    dispose(){
      if(disposed)return;
      leave();disposed=true;clearTimeout(timer);
      for(const control of [slider,number])
        for(const [type,handler] of Object.entries(listeners))control.removeEventListener(type,handler);
      reset.removeEventListener('click',restore);
      retry.removeEventListener('click',reload);
    },
  };
}
