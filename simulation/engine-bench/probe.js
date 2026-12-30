(function(){
 var errors=[], nativeBridge=!!(window.chrome&&window.chrome.webview), wifi=location.pathname==='/';
 var cmds=0;
 addEventListener("error",function(e){if(e.message)errors.push(String(e.message).slice(0,200))});
 addEventListener("unhandledrejection",function(e){errors.push(String(e.reason).slice(0,200))});
 if(!nativeBridge){
  window.chrome=window.chrome||{};
  window.chrome.webview={postMessage:function(){cmds++},addEventListener:function(){}, removeEventListener:function(){}};
 }
 function probe(phase){
   var doc=document, rect=doc.querySelector(wifi?'#app main':'.DesktopTitle');
   var d={phase:phase, originalBridge:nativeBridge,inner:[innerWidth,innerHeight],errors:errors.slice(0,4),mockedPosts:cmds,
     title:!!(rect&&rect.getBoundingClientRect().width),cards:doc.querySelectorAll('[data-open]').length,
     wifiTabs:doc.querySelectorAll('#app aside nav > button').length,
     monitor:!!doc.querySelector('#app main header h2'),sms:doc.querySelectorAll('main .space-y-3 > .group.cursor-pointer').length,
     settings:!!doc.querySelector('[data-setting="mifiButton"]'),
     backdrop:!!(window.CSS&&CSS.supports('backdrop-filter','blur(8px)')), animation:!!Element.prototype.animate, resize:!!window.ResizeObserver,intersection:!!window.IntersectionObserver,
     hasSelector:!!(window.CSS&&CSS.supports('selector(:has(*))')),grid:!!(window.CSS&&CSS.supports('display','grid'))};
   var x=new XMLHttpRequest();x.open('POST','/__stats');x.send(JSON.stringify(d));
 }
 setTimeout(function(){probe('home')},2200);
 setTimeout(function(){
    if(wifi){ if(window.__mifiMove) window.__mifiMove('sms'); }
    else {var settings=document.querySelector('[data-titlebar-settings]'); if(settings)settings.click();}
 },3200);
 setTimeout(function(){probe('switch')},5700);
 setTimeout(function(){probe('end')},9200);
})();
