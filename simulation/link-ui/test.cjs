const {chromium}=require('playwright'),assert=require('node:assert/strict'),path=require('node:path'),fs=require('node:fs');
const ui=path.resolve(__dirname,'../../Lumedesktop-1.1.7',process.argv.includes('--built')?'build-artifacts/native-rebuild/release/ui':'native-rebuild/ui');
const types={'.html':'text/html','.css':'text/css','.js':'text/javascript','.woff2':'font/woff2','.json':'application/json','.svg':'image/svg+xml','.png':'image/png','.jpg':'image/jpeg','.ttf':'font/ttf'};
const errors=[],external=[],requests=[];
(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true,args:['--disable-background-networking','--no-first-run','--disable-gpu']});
 try{
 const context=await browser.newContext({viewport:{width:1320,height:820},locale:'zh-CN',serviceWorkers:'block'});
 await context.route('**/*',async route=>{
   const url=new URL(route.request().url()), name=decodeURIComponent(url.pathname), file=path.resolve(ui,'.'+name);
   if (url.origin==='https://lume.local'&&file.startsWith(ui+path.sep)&&fs.existsSync(file)){
     requests.push(name);
     return route.fulfill({status:200,path:file,contentType:types[path.extname(file)]||'application/octet-stream'});
   }
   external.push(url.origin);return route.abort();
 });
 const page=await context.newPage();
 page.on('pageerror',e=>{errors.push(e.message);console.log('Script error:',e.message)});
 page.setDefaultTimeout(12000);
 await page.addInitScript(()=>{
   window.chrome=window.chrome||{};
   const events=new EventTarget();
   window.calls=[];window.copied=[];window.fail='';window.noCopy=false;window.silent=false;
   window.mock={version:1,type:'link-state',enabled:false,error:'',addresses:[{name:'Wi-Fi',ip:'192.168.1.36'},{name:'Tailscale',ip:'100.87.21.4'}],port:6779,
                progress:[],watching:'',progressStatus:'',codex:false};
   window.progressRows=[{id:'0022446688aabbcc',name:'StudioSetup.exe  #1',percent:38},{id:'aabbccddeeff0011',name:'FileManager.exe  #2',percent:66}];
   window.setProgress=(mode,items=[],id='')=>{
     Object.assign(mock,{progress:structuredClone(items),watching:id,progressStatus:mode});hostPost(mock);
   };
   window.hostPost=d=>events.dispatchEvent(new MessageEvent('message',{data:structuredClone(d)}));
   Object.defineProperty(navigator,'clipboard',{configurable:true,value:{
    readText(){throw Error('Reading is never allowed.');},
    async writeText(s){if(window.noCopy)throw Error('denied');window.copied.push(s);}
   }});
   window.chrome.webview={
     postMessage(m){
       if(m.scope==='systemGlass'&&m.action==='snapshot'){
         setTimeout(()=>hostPost({version:1,type:'system-glass-state',enabled:false,material:3,start:true,explorer:true,notifications:true,settings:true,applied:0,unavailable:0,error:''}),10);
         return;
       }
       if(m.scope!=='link')return;
       calls.push(m);
       if(window.silent)return;
       const failed=window.fail;
       window.fail='';
       if(!failed){
         if(m.action==='enable')mock.enabled=true;
         if(m.action==='disable')Object.assign(mock,{enabled:false,codex:false,progress:[],watching:'',progressStatus:''});
         if(m.action==='scanProgress')Object.assign(mock,{progress:[],watching:'',progressStatus:'scanning'});
         if(m.action==='stopProgress')Object.assign(mock,{progress:[],watching:'',progressStatus:''});
         if(m.action==='watchProgress')Object.assign(mock,{watching:m.value,progressStatus:'watching'});
         if(m.action==='codex')mock.codex=m.value;
       }
       setTimeout(()=>hostPost({...mock,error:failed}),25);
     },
     addEventListener(...args){events.addEventListener(...args)},removeEventListener(...args){events.removeEventListener(...args)}
   };
 });
 await page.goto('https://lume.local/index.html');
 const top='[data-action="link-toggle"]',open='[data-open="link"]',refresh='[data-ln="refresh"]';
 const checked=async yes=>page.waitForSelector(top+'[aria-checked="'+yes+'"]:enabled');
 const settled=async()=>page.waitForSelector('.ln-inner[aria-busy="false"]');
 const shot=async name=>{await page.waitForTimeout(320);await page.screenshot({path:path.join(__dirname,name+'.png')})};
 await checked(false);
 assert.equal(await page.locator('[data-open]').count(),10);
 assert(!requests.some(it=>it.includes('/link.')));
 await shot('home');
 await page.click(top);await checked(true);
 await page.click(top);await page.waitForSelector('.ln-confirm[open]');
 await shot('stop-confirmation');
 await page.keyboard.press('Escape');await page.waitForSelector('dialog',{state:'detached'});
 assert.equal(await page.evaluate(()=>calls.some(m=>m.action==='disable')),false);
 await page.click(open);await settled();
 assert.equal(await page.locator('.ln-status').innerText(),'已启动');
 assert.equal(await page.locator('.ln-addresses code').count(),2);
 assert.equal(await page.locator('.ln-port b').innerText(),'6779');
 assert.equal(await page.evaluate(()=>copied.length),0);
 assert(!/已配对|已连接/.test(await page.locator('.ln-service').innerText()));
 await shot('link');
 const scan='[data-ln="scanProgress"]',watch='[data-ln="watchProgress"]',stop='[data-ln="stopProgress"]',codex='[data-action="link-codex"]';
 const alerts=mode=>page.waitForSelector('.ln-alerts[data-mode="'+mode+'"]');
 assert.equal(await page.locator(codex).getAttribute('aria-checked'),'false');
 assert.match(await page.locator('#ln-codex-help').innerText(),/对话名称、问题和选项/);
 await page.click(codex);await settled();
 assert.deepEqual(await page.evaluate(()=>calls.at(-1)),{scope:'link',version:1,action:'codex',value:true});
 assert.equal(await page.locator(codex).getAttribute('aria-checked'),'true');
 await page.click(scan);await alerts('scanning');await settled();
 assert(await page.locator(stop).isEnabled());
 await page.click(stop);await settled();
 assert.equal(await page.evaluate(()=>calls.at(-1).action),'stopProgress');
 await page.click(scan);await settled();await page.evaluate(()=>setProgress('unsupported'));await alerts('unsupported');
 assert.match(await page.locator('.ln-progress-status').innerText(),/未找到/);
 await page.click(scan);await settled();await page.evaluate(()=>setProgress('',progressRows));await alerts('');
 assert.equal(await page.locator(watch).count(),2);
 await shot('progress-choose');
 await page.locator(watch).last().click();await alerts('watching');await settled();
 assert.deepEqual(await page.evaluate(()=>calls.at(-1)),{scope:'link',version:1,action:'watchProgress',value:'aabbccddeeff0011'});
 assert.equal(await page.locator('.ln-task').count(),1);
 assert.equal(await page.locator('progress').getAttribute('value'),'66');
 await page.evaluate(()=>{mock.progress[1].percent=88;hostPost(mock)});
 assert.equal(await page.locator('progress').getAttribute('value'),'88');
 await shot('progress-watching');
 await page.setViewportSize({width:1320,height:1190});await shot('progress-full');await page.setViewportSize({width:1320,height:820});
 await page.evaluate(()=>{mock.progress[1].percent=100;setProgress('done',mock.progress)});await alerts('done');
 assert.equal(await page.locator('.ln-complete').count(),1);
 assert.equal(await page.locator(watch+':enabled').count(),1);
 await page.evaluate(()=>setProgress('lost'));await alerts('lost');
 assert.match(await page.locator('.ln-progress-status').innerText(),/消失/);
 await page.evaluate(()=>setProgress('',[{...progressRows[0],name:'<svg onload=alert(1)>'}]));
 assert.equal(await page.locator('.ln-task svg').count(),0);
 assert.equal(await page.locator('.ln-task bdi').textContent(),'<svg onload=alert(1)>');
 await page.evaluate(()=>setProgress(''));
 await page.click('[data-ln="openApk"]');await settled();
 assert.equal(await page.evaluate(()=>calls.at(-1).action),'openApk');
 await page.locator('[data-ln="copy"]').nth(1).click();
 assert.deepEqual(await page.evaluate(()=>copied),['100.87.21.4']);
 await page.evaluate(()=>window.noCopy=true);
 await page.locator('[data-ln="copy"]').first().click();
 assert.equal(await page.evaluate(()=>document.getSelection().toString()),'192.168.1.36');
 await page.click(refresh);await settled();
 assert.equal(await page.evaluate(()=>calls.at(-1).action),'refresh');
 await page.click(top);await page.click('[data-ln="cancel"]');await checked(true);
 await page.click(top);await page.click('[data-ln="stop"]');await checked(false);
 assert.equal(await page.evaluate(()=>calls.at(-1).action),'disable');
 await shot('disabled');
 assert(await page.locator(codex).isDisabled()&&await page.locator(scan).isDisabled());
 assert.equal(await page.locator(codex).getAttribute('aria-checked'),'false');
 for(const error of ['missing','integrity','running','busy','start','stopped','folder']){
  await page.evaluate(e=>window.fail=e,error);
  await page.click(top);await settled();
  assert(await page.locator('.ln-alert').isVisible());
  await checked(false);
 }
 await page.click(top);await checked(true);
 await page.evaluate(()=>hostPost({...mock,addresses:[{ip:'10.1.1.1',name:'<img onerror=alert(1)>'.repeat(9)}]}));
 assert.equal(await page.locator('.ln-address img').count(),0);
 assert.equal(await page.locator('.ln-address>.ln-body').textContent(),'<img onerror=alert(1)>'.repeat(9));
 await page.evaluate(()=>hostPost({...mock,addresses:[]}));
 assert.match(await page.locator('.ln-addresses').innerText(),/未检测/);
 assert(await page.evaluate(async()=>{
   const {validHostMessage,createBridge}=await import('./bridge.js');
   let deliveries=0;const b=createBridge({postMessage(){deliveries++}});
   return validHostMessage(mock)&&!validHostMessage({...mock,code:'unwanted'})&&
     !validHostMessage({...mock,codex:1})&&!validHostMessage({...mock,progressStatus:'injected'})&&
     !validHostMessage({...mock,progress:[progressRows[0],progressRows[0]]})&&
     !validHostMessage({...mock,progress:[{...progressRows[0],percent:101}]})&&
     !validHostMessage({...mock,progressStatus:'watching',watching:progressRows[0].id})&&
     !validHostMessage({...mock,progress:[{...progressRows[0],name:'\nreceipt'}]})&&
     !b.localFeature('link','scanProgress',{value:'x'})&&!b.localFeature('link','codex',{value:1})&&
     !b.localFeature('link','watchProgress',{value:'../../escape'})&&!b.localFeature('link','watchProgress',{value:'1234'})&&
     !validHostMessage({...mock,error:'injected'})&&!validHostMessage({...mock,port:65536})&&
     !validHostMessage({...mock,addresses:[{ip:'https://example.net',name:''}]})&&
     !validHostMessage({...mock,addresses:[{ip:'1.2.3.4',name:'test'}]})&&
     !b.localFeature('link','copyCode')&&!b.localFeature('link','openApk',{path:'no'})&&
     !b.localFeature('link','enable',{enabled:true})&&!deliveries;
 }));
 await page.click('[data-action="back"]');
 await page.fill('.SearchInput','互联');await page.press('.SearchInput','Enter');
 assert.equal(await page.locator('[data-open]').count(),1);
 for(const [lang,theme,width,height] of [['zh-CN','dark-violet',452,498],['zh-TW','light-blue',900,640],['en','dark-violet',472,595],['en','light-blue',1220,886]]){
   await page.setViewportSize({width,height});
   await page.evaluate(async([lang,theme])=>{
      (await import('./localization.js')).setLanguage(lang);document.documentElement.dataset.uiTheme=theme;
   },[lang,theme]);
   await page.click(open);await settled();
   await page.evaluate(()=>setProgress('',[{...progressRows[0],name:'W'.repeat(72)},progressRows[1]]));
   await shot('link-'+lang+width);
   const overflow=await page.evaluate(()=>Array.from(document.querySelectorAll('.ln-scroll,.ln-inner,.ln-card,.ln-flex,.ln-btn')).filter(el=>el.scrollWidth>el.clientWidth+1).map(el=>el.className));
   assert.deepEqual(overflow,[],lang+width);
   await page.click('[data-action="back"]');
 }
 await page.emulateMedia({reducedMotion:'reduce'});
 await page.click(open);await settled();
 assert.equal(await page.locator('.ln-card').first().evaluate(el=>getComputedStyle(el).animationName),'none');
 assert.deepEqual(errors,[]);assert.deepEqual(external,[]);
 console.log('PASS Link, ten cards, lazy load, stop confirmation + Escape, progress scan / selection / completion / loss / cancellation, Codex switch, protocol limits, errors, IP copy fallback, Android folder, refresh, search, 3 languages, 2 themes, narrow + reduced motion. No network, clipboard or device I/O.');
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});

