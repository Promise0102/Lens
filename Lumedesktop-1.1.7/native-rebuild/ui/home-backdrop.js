const valid=n=>Number.isInteger(n)&&n>=0&&n<=100;

const defaultTransparency=100;
const defaultMaterial='liquid-glass';

// Native composition provides glass and blur. The page adds acrylic tint and solid fill.
export function mountHomeBackdrop(field,bridge) {
  const app=field.ownerDocument.querySelector('#app');
  const slider=field.querySelector('#home-transparency');
  const number=field.querySelector('#home-transparency-number');
  const materials=field.querySelectorAll('[data-home-material]');
  const reset=field.querySelector('[data-home-reset]');
  const retry=field.querySelector('[data-home-retry]');
  const status=field.querySelector('[role="status"]');
  let confirmed=null, desired=defaultTransparency, draft=null, inFlight=null, timer=0, keys=0;
  let material=defaultMaterial, confirmedMaterial=defaultMaterial;
  let labels={},error='',disposed=false;
  function message(value) {
    error=value;
    status.hidden=!error;
    retry.hidden=error!=='backdropOffline';
    status.querySelector('span').textContent=labels[error]||'';
  }
  function paint(value,keepNumber=false) {
    // Live drafts stay in the manager. Only committed values reach the host.
    app?.style.setProperty('--home-transparency',value+'%');
    if(app&&app.dataset.managerMaterial!==material)app.dataset.managerMaterial=material;
    app?.classList.toggle('home-solid',value===0);
    field.style.setProperty('--home-preview-opacity',String((100-value)/100));
    slider.style.setProperty('--range-progress',value+'%');
    slider.setAttribute('aria-valuetext',value+'%');
    slider.value=String(value);
    if(!keepNumber)number.value=String(value);
    slider.disabled=number.disabled=confirmed===null;
    for(const button of materials){
      button.disabled=confirmed===null;
      button.setAttribute('aria-pressed',String(material===button.dataset.homeMaterial));
    }
    reset.disabled=confirmed===null||(value===defaultTransparency&&material===defaultMaterial);
  }
  function show() {
    if(draft===null)paint(desired);
  }
  function fail() {
    inFlight=null;draft=null;desired=confirmed??defaultTransparency;
    material=confirmedMaterial;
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
    if(confirmed!==null&&(desired!==confirmed||material!==confirmedMaterial))send('set',{value:desired,material});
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
    confirmedMaterial=data.material??defaultMaterial;
    // A drag, material change or reset can arrive before the previous save completes.
    const queued=sent?.action==='set'&&(desired!==sent.value||material!==sent.material);
    if(!queued){desired=confirmed;material=confirmedMaterial;}
    message(data.error?'backdropSave':'');show();
    if(queued&&!keys)flush();
  }
  const chooseMaterial=e=>{material=e.currentTarget.dataset.homeMaterial;commit(desired);};
  const restore=()=>{clearTimeout(keys);keys=0;material=defaultMaterial;commit(defaultTransparency);};
  const reload=()=>{message('');send('snapshot',{});};
  const listeners={input,change,keydown:key,focusout:leave};
  for(const control of [slider,number])
    for(const [type,handler] of Object.entries(listeners))control.addEventListener(type,handler);
  reset.addEventListener('click',restore);
  for(const button of materials)button.addEventListener('click',chooseMaterial);
  retry.addEventListener('click',reload);
  paint(defaultTransparency);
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
      for(const button of materials)button.removeEventListener('click',chooseMaterial);
      retry.removeEventListener('click',reload);
    },
  };
}
