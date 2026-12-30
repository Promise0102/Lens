// No external pages, credentials, profiles or router connections. Route both
// test origins to the build output and fixed demo responses, rejecting all others.
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const fs=require('node:fs'),path=require('node:path');
const root=path.resolve(__dirname,'..'),ui=path.resolve(root,'Lumedesktop-1.1.7/build-artifacts/native-rebuild/release/ui');
const at=name=>fs.readFileSync(path.join(root,'MiFi-client/src',name),'utf8');
const demo=JSON.parse(fs.readFileSync(path.join(root,'MiFi-client/vendor/preview.json'),'utf8'));
const types={'.html':'text/html','.css':'text/css','.js':'text/javascript','.woff2':'font/woff2','.json':'application/json','.svg':'image/svg+xml','.png':'image/png','.jpg':'image/jpeg','.ttf':'font/ttf'};
const failed=[],external=[];
(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true,args:['--disable-background-networking','--no-first-run','--disable-gpu']});
 try{
 const context=await browser.newContext({viewport:{width:1440,height:816},locale:'zh-CN',serviceWorkers:'block'});
 await context.route('**/*',async rt=>{
   const url=new URL(rt.request().url()), leaf=decodeURIComponent(url.pathname);
   if (url.origin==='https://lume.local'){
    const file=path.resolve(ui,'.'+leaf);
    if (file.startsWith(ui+path.sep) && fs.existsSync(file)) return rt.fulfill({status:200,path:file,contentType:types[path.extname(file)]||'application/octet-stream'});
   } else if (url.origin==='https://udx710-preview.invalid' && Object.hasOwn(demo,leaf)) {
    return rt.fulfill({status:200,body:demo[leaf],contentType:leaf==='/'?'text/html':types[path.extname(leaf)]||'application/json'});
   }
   external.push(url.origin);return rt.abort();
 });
 const page=await context.newPage();
 page.on('pageerror',e=>{failed.push(e.message);console.log('Script error:',e.message)});
 page.setDefaultTimeout(18000);
 await page.addInitScript(()=>{window.chrome=window.chrome||{};let sink=window.simMessages=[],events=new EventTarget();
 window.chrome.webview={postMessage(m){sink.push(m)},addEventListener(...args){events.addEventListener(...args)},removeEventListener(...args){events.removeEventListener(...args)}};
 window.hostPost=data=>events.dispatchEvent(new MessageEvent('message',{data}));});
 await page.goto('https://lume.local/index.html');
 await page.waitForSelector('.DesktopTitle');
 await page.evaluate(()=>{hostPost({type:'mifi-state',version:1,enabled:true,running:true,showButton:true,material:'liquid-glass',error:''});hostPost({type:'middleClose-state',version:1,enabled:true,error:''});hostPost({type:'controlCenter-state',version:1,material:'follow',error:''})});
 if(process.argv.includes('--wallpaper')){
   const message=JSON.parse(require('node:child_process').execFileSync(path.join(__dirname,'check-desktop-still.exe'),['--json'],{windowsHide:true,maxBuffer:3100000,encoding:'utf8'}));
   await page.evaluate(data=>window.hostPost(data),message);
   await page.waitForSelector('#app.has-still');
   assert(await page.evaluate(()=>getComputedStyle(document.querySelector('#app')).backgroundImage.includes('data:image/jpeg')));
   console.log('PASS Wallpaper Engine still received and painted');
 }
 await page.waitForTimeout(430);
 const home=await page.locator('body').innerText();
 assert(home.includes('桌面美化')&&home.includes('WiFi 小窗')&&home.includes('中键关闭窗口'));
 assert(!/我的壁纸|官方壁纸|首页|问题反馈|关于/.test(home));
 await page.screenshot({path:path.join(__dirname,'desktop.png')});
 await page.click('[data-open="middleClose"]');
 await page.waitForSelector('[data-action="middleClose-toggle"]');
 assert(await page.locator('[data-dock-material]').count()===4);
 await page.click('[data-action="back"]');
 await page.click('[data-open="mifi"]');
 await page.waitForSelector('[data-mifi-material="acrylic"]');
 await page.waitForTimeout(350);
 await page.screenshot({path:path.join(__dirname,'wifi-material.png')});
 assert.equal(await page.locator('[data-mifi-material]').count(),4);
 await page.click('[data-mifi-material="acrylic"]');
 assert(await page.evaluate(()=>simMessages.some(m=>m?.scope==='mifi' && m.action==='material' && m.value==='acrylic')));
 await page.evaluate(()=>hostPost({type:'mifi-state',version:1,enabled:true,running:true,showButton:true,material:'acrylic',error:''}));
 await page.click('[data-action="back"]');
 await page.click('[data-open="dock"]');
 await page.click('[data-tab="controlCenter"]');
 await page.waitForSelector('[data-control-center-material="liquid-glass"]');
 await page.click('[data-control-center-material="liquid-glass"]');
 assert(await page.evaluate(()=>simMessages.some(m=>m?.scope==='controlCenter' && m.action==='liquid-glass')));
 await page.evaluate(()=>hostPost({type:'controlCenter-state',version:1,material:'liquid-glass',error:''}));
 await page.waitForTimeout(380);
 await page.screenshot({path:path.join(__dirname,'control-center-appearance.png')});
 console.log('PASS dedicated WiFi and Control Center material messages.');
 await page.click('[data-titlebar-settings]');
 await page.waitForSelector('[data-setting="mifiButton"]');
 const settings=await page.locator('body').innerText();
 assert(!/问题反馈|关于|我的壁纸|官方壁纸|首页/.test(settings));
 assert(settings.includes('显示 WiFi 管理按钮'));
 await page.click('[data-setting="mifiButton"]');
 assert(await page.evaluate(()=>simMessages.some(m=>m?.scope==='mifi' && m.action==='hideButton')));
 console.log('PASS desktop and settings, including management-button toggle.');
 await page.setViewportSize({width:450,height:555});
 await page.goto('https://udx710-preview.invalid/');
 await page.waitForSelector('#app main header h2');
 const script=at('navigation.js')+'('+JSON.stringify(at('compact.css')+'\n'+at('glass.css'))+', "monitor","https://udx710-preview.invalid")';
 // Neither an ordinary browser nor a page on another origin may switch
 // into compact mode, even if a stale copy of the script is evaluated.
 const plain=await browser.newContext({viewport:{width:1366,height:820},locale:'zh-CN',serviceWorkers:'block'});
 await plain.route('**/*',async route=>{
   const u=new URL(route.request().url()),leaf=decodeURIComponent(u.pathname);
   if(u.origin==='https://udx710-preview.invalid'&&Object.hasOwn(demo,leaf))
     return route.fulfill({status:200,body:demo[leaf],contentType:leaf==='/'?'text/html':types[path.extname(leaf)]||'application/json'});
   return route.abort();
 });
 const full=await plain.newPage();
 await full.goto('https://udx710-preview.invalid/');
 await full.waitForSelector('#app main header h2');
 const checkFull=async()=>{
   assert(await full.locator('aside').isVisible());
   assert(await full.locator('main header h2').isVisible());
   assert(await full.getByText('系统详情',{exact:true}).first().isVisible());
   assert(await full.locator('aside nav > button:visible').count()>4);
   assert.equal(await full.locator('[data-mifi-section],[data-mifi-system-details],[data-lumadesk-wifi]').count(),0);
   assert(await full.evaluate(()=>typeof window.__mifiMove==='undefined'));
 };
 await checkFull();
 await full.evaluate(script);
 await checkFull();
 await page.evaluate(script.replace('"https://udx710-preview.invalid"', '"https://unexpected.invalid"'));
 assert(await page.evaluate(()=>typeof window.__mifiMove==='undefined'));
 await page.evaluate(script);await page.waitForTimeout(400);
 assert.equal(await page.locator('[data-mifi-section]').count(),4);
 assert.equal(await page.locator('style[data-lumadesk-wifi]').count(),1);
 await checkFull();
 await full.reload();await full.waitForSelector('#app main header h2');
 await checkFull();
 console.log('PASS normal browser menu entries:',await full.locator('aside nav > button:visible').count(),'compact: 4');
 await full.screenshot({path:path.join(__dirname,'wifi-full-browser.png')});
 await plain.close();
 assert(!await page.locator('main header h2').isVisible());
 assert(!await page.locator('aside').isVisible());
 assert(!await page.locator('main button:has(.fa-bars)').first().isVisible());
 assert(!await page.getByText('系统详情',{exact:true}).first().isVisible());
 assert(await page.getByText('当前连接频段',{exact:true}).first().isVisible());
 await page.screenshot({path:path.join(__dirname,'monitor.png')});
 await page.evaluate(()=>window.__mifiMove('sms'));
 await page.waitForSelector('main .space-y-3 > .group.cursor-pointer');
 await page.waitForTimeout(500);
 const first=await page.evaluate(()=>document.querySelector('main .space-y-3 > .group.cursor-pointer').innerText);
 console.log('Mock first row:',first.slice(0,53));
 const data=JSON.parse(demo['/api/sms'])[0],d=new Date(data.timestamp*1000),pad=n=>String(n).padStart(2,'0');
 const time=pad(d.getMonth()+1)+'/'+pad(d.getDate())+' '+pad(d.getHours())+':'+pad(d.getMinutes());
 await page.evaluate(msg=>{window.__lumaNewSms=[msg];dispatchEvent(new Event('luma-newsms'))},{sender:data.sender,time,text:data.content});
 await page.waitForTimeout(430);
 await page.screenshot({path:path.join(__dirname,'sms.png')});
 console.log('Highlighted inbox rows:',await page.locator('[data-luma-new-sms]').count());
 assert.equal(await page.locator('[data-luma-new-sms]').count(),1);
 await page.evaluate(()=>{window.__lumaNewSms=[];dispatchEvent(new Event('luma-newsms'))});
 assert.equal(await page.locator('[data-luma-new-sms]').count(),0);
 assert.equal(failed.length,0);
 console.log('PASS hidden controls, monitoring, inbox highlight and clearance. All external requests blocked.',external);
 }finally {await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});

