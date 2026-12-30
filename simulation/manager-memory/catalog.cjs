// Offline lifecycle checks with native messages; no real settings or profiles.
const {chromium}=require('playwright'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path');
const ui=path.resolve(__dirname,'../../Lumedesktop-1.1.7',process.argv.includes('--built')?'build-artifacts/native-rebuild/release/ui':'native-rebuild/ui');
const types={'.html':'text/html','.css':'text/css','.js':'text/javascript','.jpeg':'image/jpeg','.jpg':'image/jpeg','.png':'image/png','.woff2':'font/woff2','.webp':'image/webp','.svg':'image/svg+xml','.otf':'font/otf','.ttf':'font/ttf'};
(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true,args:['--disable-background-networking','--no-first-run','--disable-gpu']});
 try{
   const context=await browser.newContext({viewport:{width:860,height:440},locale:'zh-CN',serviceWorkers:'block'});
   const external=[],errors=[];
   await context.route('**/*',async route=>{
     const u=new URL(route.request().url()),file=path.resolve(ui,'.'+decodeURIComponent(u.pathname));
     if(u.origin==='https://lume.local'&&file.startsWith(ui+path.sep)&&fs.existsSync(file))
       return route.fulfill({path:file,contentType:types[path.extname(file)]||'application/octet-stream'});
     external.push(u.origin);return route.abort();
   });
   const page=await context.newPage();
   page.setDefaultTimeout(5000);
   page.on('pageerror',e=>errors.push(e.message));
   await page.addInitScript(()=>{
     const events=new EventTarget();window.sent=[];window.chrome=window.chrome||{};
     window.chrome.webview={postMessage:m=>sent.push(m),addEventListener:events.addEventListener.bind(events),removeEventListener:events.removeEventListener.bind(events)};
     window.nativeVisibility=(visible,generation)=>events.dispatchEvent(new MessageEvent('message',{data:{version:1,type:'visibility',visible,generation}}));
     window.emptyOrganizer=()=>events.dispatchEvent(new MessageEvent('message',{data:{
       version:1,type:'organizer-state',enabled:false,running:false,locked:false,material:'frosted-glass',width:420,height:392,
       materialStatus:'inactive',loadStatus:'loaded',result:'snapshot',error:'',saved:false,title:'',count:0,instance:0,instances:0,
       selectedCollectionId:'',iconScale:70,iconSpacing:8,showNames:true,collectNew:false,mode:'expanded',layout:'icons',collections:[]
     }}));
   });
   const url='https://lume.local/index.html';
   async function launch(hash=''){
     await page.goto('about:blank');
     await page.goto(url+hash);await page.waitForFunction(()=>window.sent.includes('v1|ready'));
     await page.evaluate(()=>emptyOrganizer());
   }
   const sleep=async(gen=1)=>page.evaluate(g=>{
     sent.length=0;nativeVisibility(false,g);
     return sent.filter(m=>m?.scope==='lifecycle').map(m=>({action:m.action,scroll:m.scroll}));
   },gen);
   for(const widgets of [false,true]){
     await launch();
     if(widgets)await page.click('[data-open="widgets"]');
     const pos=await page.locator('.CardGrid').evaluate(g=>{g.scrollTop=131;return g.scrollTop;});
     assert(pos>0);
     const ack=await sleep();
     assert.deepEqual(ack,[{action:widgets?'idleWidgets':'idleHome',scroll:Math.round(pos)},{action:'cleanup',scroll:undefined}]);
     await launch('#resume-'+(widgets?'widgets':'home')+'-'+ack[0].scroll);
     assert.equal(await page.locator('.widget-catalog').count(),widgets?1:0);
     assert.equal(page.url(),url);
     const restored=await page.locator('.CardGrid').evaluate(g=>g.scrollTop);
     assert(Math.abs(restored-pos)<1);
     if(widgets){await page.click('.list-back button');assert.equal(await page.locator('.desktop-toolbar').count(),1);}
     console.log('PASS',widgets?'widgets':'home','scroll',pos,'->',restored);
   }
   await launch();
   await page.fill('.SearchInput','unsaved query');
   assert.deepEqual((await sleep()).map(x=>x.action),['cleanup']);
   await page.evaluate(()=>nativeVisibility(true,2));
   assert.equal(await page.locator('.SearchInput').inputValue(),'unsaved query');
   await launch();
   await page.click('[data-titlebar-settings]');
   assert.deepEqual((await sleep()).map(x=>x.action),['cleanup']);
   await launch();
   await page.evaluate(()=>document.querySelector('.CardGrid').setAttribute('aria-busy','true'));
   assert.deepEqual((await sleep()).map(x=>x.action),['cleanup']);
   assert.deepEqual(errors,[]);assert.deepEqual(external,[]);
   console.log('PASS query, settings, pending state preserved, no external requests.');
 } finally {await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
