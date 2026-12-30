// Offline-only host simulation for the native island settings. No player or songs.
const {chromium}=require('playwright'),assert=require('node:assert/strict'),path=require('node:path'),fs=require('node:fs');
const ui=path.resolve(__dirname,'../../Lumedesktop-1.1.7',process.argv.includes('--built')?'build-artifacts/native-rebuild/release/ui':'native-rebuild/ui');
const types={'.html':'text/html','.css':'text/css','.js':'text/javascript','.woff2':'font/woff2','.json':'application/json','.svg':'image/svg+xml','.png':'image/png','.jpg':'image/jpeg','.ttf':'font/ttf'};
const errors=[],external=[];
(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true,args:['--disable-background-networking','--no-first-run','--disable-gpu']});
 try{
 const context=await browser.newContext({viewport:{width:1320,height:820},locale:'zh-CN',serviceWorkers:'block'});
 await context.route('**/*',async route=>{
   const url=new URL(route.request().url()),name=decodeURIComponent(url.pathname),file=path.resolve(ui,'.'+name);
   if (url.origin==='https://lume.local'&&file.startsWith(ui+path.sep)&&fs.existsSync(file))
     return route.fulfill({status:200,path:file,contentType:types[path.extname(file)]||'application/octet-stream'});
   external.push(url.origin);return route.abort();
 });
 const page=await context.newPage();page.setDefaultTimeout(9000);
 page.on('pageerror',e=>{errors.push(e.message);console.error(e.message)});
 await page.addInitScript(()=>{
   window.chrome=window.chrome||{};
   const calls=window.calls=[],events=new EventTarget();
   const base={version:1,type:'lyric-overlay-state',enabled:true,fullscreen:true,online:false,localPlayer:true,fontSize:13,offsetMs:0,source:'waiting',error:''};
   window.mock={...base};
   window.hostPost=data=>events.dispatchEvent(new MessageEvent('message',{data:{...data}}));
   window.chrome.webview={
     postMessage(m){
       if(m.scope!=='lyricOverlay')return;
       calls.push(m);
       if(window.silent)return;
       if(window.fail){let error=window.fail;window.fail='';setTimeout(()=>hostPost({...mock,error}),15);return;}
       if(m.action==='set'){mock[m.key]=m.value;if(m.key==='enabled')mock.source=m.value?'waiting':'off';}
       else if(m.action==='preview')mock.source='preview';
       else if(m.action==='reset')Object.assign(mock,base);
       setTimeout(()=>hostPost(mock),15);
     },
     addEventListener(...args){events.addEventListener(...args)},removeEventListener(...args){events.removeEventListener(...args)}
   };
 });
 await page.goto('https://lume.local/index.html');
 const settled=()=>page.waitForSelector('[data-lyric-overlay][aria-busy="false"]');
 const open=async()=>{await page.click('[data-open="dynamicIsland"]');await page.click('[data-tab="lyrics"]');await settled()};
 const selector=k=>'[data-action="lyric-'+k+'"]';
 const checked=k=>page.getAttribute(selector(k),'aria-checked');
 const command=k=>'[data-lyric-command="'+k+'"]';
 const click=async s=>{await page.click(s);await settled()};
 const badge=()=>page.getAttribute('[data-lyric-source]','data-lyric-source');
 const shot=filename=>page.screenshot({path:path.join(__dirname,filename+'.png')});
 await open();
 await shot('settings');
 assert.equal(await page.locator('.lyric-overlay [role=switch]').count(),4);
 assert.equal(await page.locator('.lyric-capsule').count(),1);
 assert.equal(await badge(),'waiting');
 assert.equal(await page.inputValue('#lyric-fontSize'),'13');
 assert.equal(await page.getAttribute('#lyric-fontSize','min'),'11');
 assert.equal(await page.getAttribute('#lyric-fontSize','max'),'17');
 assert.equal(await page.locator('[data-lyric-position]').count(),0);
 const copy=await page.innerText('.lyric-overlay');
 assert(!/SMTC|BetterNCM|独立窗口|桥接/i.test(copy));
 for(const phrase of ['网易云在线歌词','歌名和歌手','逐字时间','YesPlayMusic','无需登录','识别本机网易云音乐','五行滚动歌词','封面主色','Windows 媒体会话'])assert(copy.includes(phrase));
 assert.equal(await checked('online'),'false');
 assert(await page.evaluate(async()=>{
   const {validHostMessage,createBridge}=await import('./bridge.js');
   const calls=[];const bridge=createBridge({postMessage:m=>calls.push(m)});
   const bad=[{source:'unknown'},{source:'bridge'},{version:2},{fullscreen:1},{enabled:'true'},{online:1},{online:'true'},{online:null},{localPlayer:1},{localPlayer:'false'},{localPlayer:null},{fontSize:10},{fontSize:18},{fontSize:13.3},{offsetMs:-3001},{position:'bottom'},{error:'port'},{payload:'x'}];
   const legacy={...mock};delete legacy.online;delete legacy.localPlayer;
   return validHostMessage(mock)&&validHostMessage(legacy)&&validHostMessage({...legacy,online:false})&&validHostMessage({...mock,online:true,localPlayer:false})&&bad.every(e=>!validHostMessage({...mock,...e}))&&
     !bridge.lyricOverlay('set',{key:'localPlayer',value:0})&&!bridge.lyricOverlay('set',{key:'online',value:'true'})&&!bridge.lyricOverlay('set',{key:'position',value:'top'})&&
     !bridge.lyricOverlay('set',{key:'fontSize',value:18})&&!bridge.lyricOverlay('set',{key:'offsetMs',value:3001})&&
     !bridge.lyricOverlay('preview',{extra:true})&&!calls.length;
 }));
 assert.equal(await checked('localPlayer'),'true');
 await page.evaluate(()=>{const previous={...mock,enabled:false};delete previous.localPlayer;hostPost(previous)});
 assert.equal(await checked('localPlayer'),'false');await page.evaluate(()=>hostPost(mock));
 await page.evaluate(()=>window.fail='save');await click(selector('localPlayer'));
 assert.equal(await checked('localPlayer'),'true');assert(await page.locator('.lyric-alert').isVisible());
 await click(command('snapshot'));await click(selector('enabled'));
 assert.equal(await checked('enabled'),'false');assert.equal(await checked('localPlayer'),'true');
 await click(selector('localPlayer'));assert.equal(await checked('localPlayer'),'false');
 assert.deepEqual(await page.evaluate(()=>calls.at(-1)),{version:1,scope:'lyricOverlay',action:'set',key:'localPlayer',value:false});
 await click(selector('enabled'));assert.equal(await checked('enabled'),'true');assert.equal(await checked('localPlayer'),'false');
 await click(selector('localPlayer'));assert.equal(await checked('localPlayer'),'true');
 await page.evaluate(()=>window.fail='save');await click(selector('online'));
 assert.equal(await checked('online'),'false');assert(await page.locator('.lyric-alert').isVisible());
 await click(command('snapshot'));await click(selector('online'));assert.equal(await checked('online'),'true');
 assert.deepEqual(await page.evaluate(()=>calls.at(-1)),{version:1,scope:'lyricOverlay',action:'set',key:'online',value:true});
 for(const source of ['searching','nomatch','offline','online']){
   await page.evaluate(value=>hostPost({...mock,source:value}),source);
   assert.equal(await badge(),source);assert.equal(await checked('online'),'true');
   assert((await page.locator('[data-lyric-source]').innerText()).trim().length>0);
 }
 await shot('online');
 await page.evaluate(()=>{const legacy={...mock};delete legacy.online;delete legacy.localPlayer;hostPost(legacy)});
 assert.equal(await checked('online'),'false');
 await page.evaluate(()=>hostPost(mock));assert.equal(await checked('online'),'true');
 await click(selector('online'));assert.equal(await checked('online'),'false');
 for(const key of ['enabled','fullscreen']){
   await click(selector(key));assert.equal(await checked(key),'false');
   await click(selector(key));assert.equal(await checked(key),'true');
 }
 for(const [k,v] of [['fontSize',11],['fontSize',17],['offsetMs',3000],['offsetMs',-3000]]){
   const num=page.locator('#lyric-'+k+'-number');await num.fill(String(v));await num.press('Enter');await settled();
   assert.equal(await page.inputValue('#lyric-'+k),String(v));
   assert.deepEqual(await page.evaluate(()=>calls.at(-1)),{version:1,scope:'lyricOverlay',action:'set',key:k,value:v});
 }
 assert.equal(await page.evaluate(()=>getComputedStyle(document.querySelector('.lyric-lines strong')).fontSize),'17px');
 await click(command('preview'));assert.equal(await badge(),'preview');
 await click(command('openFolder'));assert.equal(await page.evaluate(()=>calls.at(-1).action),'openFolder');
 await click(command('reset'));assert.equal(await page.inputValue('#lyric-fontSize'),'13');assert.equal(await checked('localPlayer'),'true');
 assert.equal(await checked('online'),'false');
 for(const source of ['local','live','preview','timing','waiting','off']){
   await page.evaluate(v=>hostPost({...mock,source:v}),source);
   assert.equal(await badge(),source);assert.equal(await page.locator('.lyric-progress-note').isVisible(),source==='timing');
   if(source==='timing')await shot('timing');
 }
 for(const error of ['save','island','folder']){
   await page.evaluate(e=>window.fail=e,error);await click(error==='save'?selector('enabled'):command(error==='folder'?'openFolder':'preview'));
   assert.equal(await checked('enabled'),'true');assert(await page.locator('.lyric-alert').isVisible());
   await click(command('snapshot'));assert(!await page.locator('.lyric-alert').isVisible());
 }
 for(const [language,theme,w,h] of [['zh-CN','dark-violet',468,572],['zh-TW','light-blue',906,650],['en','dark-violet',465,685],['en','light-blue',1240,750]]){
   await page.click('[data-action="back"]');await page.setViewportSize({width:w,height:h});
   await page.evaluate(async([l,t])=>{(await import('./localization.js')).setLanguage(l);document.documentElement.dataset.uiTheme=t},[language,theme]);
   await open();await shot(language+'-'+w);
   const overflow=await page.evaluate(()=>Array.from(document.querySelectorAll('.lyric-overlay,.lyric-panel,.lyric-stage,.lyric-capsule,.lyric-row,.lyric-ranges,.lyric-actions,.lyric-panel .setting-range,.lyric-overlay .setting-range-controls')).filter(el=>el.scrollWidth>el.clientWidth+2).map(el=>[el.className,el.scrollWidth,el.clientWidth]));
   assert.deepEqual(overflow,[],language+w);
   await page.locator(command('openFolder')).scrollIntoViewIfNeeded();assert(await page.locator(command('openFolder')).isVisible());
   await page.locator(selector('online')).scrollIntoViewIfNeeded();assert(await page.locator(selector('online')).isVisible());
   if(w<500)await shot(language+'-sources-'+w);
 }
 await page.emulateMedia({reducedMotion:'reduce'});await click(command('preview'));
 assert.equal(await page.evaluate(()=>getComputedStyle(document.querySelector('.lyric-lines')).animationName),'none');
 await page.evaluate(()=>window.silent=true);await page.click(command('preview'));await page.waitForSelector('.lyric-alert:not([hidden])',{timeout:7000});
 assert(await page.locator(selector('enabled')).isDisabled());
 await page.evaluate(()=>window.silent=false);await click(command('snapshot'));assert(await page.locator(selector('enabled')).isEnabled());
 assert.deepEqual(errors,[]);assert.deepEqual(external,[]);
 console.log('PASS: five-line island preview, independent player detection, default-off online opt-in, legacy state, four online statuses, rollback, timing, 11–17 px, ±3000 ms, dark/light/narrow/reduced motion, no external requests.');
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
