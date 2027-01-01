const {chromium}=require('playwright'),sharp=require('sharp'),assert=require('node:assert/strict'),path=require('node:path'),fs=require('node:fs');
const ui=process.env.LENS_TEST_UI||path.resolve(__dirname,'../../Lumedesktop-1.1.7',process.argv.includes('--built')?'build-artifacts/native-rebuild/release/ui':'native-rebuild/ui');
const shots=process.env.LENS_TEST_SCREENSHOTS||__dirname;
const mime={'.html':'text/html','.css':'text/css','.js':'text/javascript','.woff2':'font/woff2','.json':'application/json','.svg':'image/svg+xml','.png':'image/png','.jpg':'image/jpeg','.ttf':'font/ttf'};
const faults=[],external=[];
(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true,args:['--disable-background-networking','--no-first-run']});
 try {
  const ctx=await browser.newContext({viewport:{width:1320,height:820},locale:'zh-CN',serviceWorkers:'block'});
  await ctx.route('**/*',async route=>{
    const url=new URL(route.request().url()), file=path.resolve(ui,'.'+decodeURIComponent(url.pathname));
    if(url.origin==='https://lume.local'&&file.startsWith(ui+path.sep)&&fs.existsSync(file))
      return route.fulfill({status:200,path:file,contentType:mime[path.extname(file)]||'application/octet-stream'});
    external.push(url.origin);return route.abort();
  });
  const page=await ctx.newPage();
  page.on('pageerror',e=>{faults.push(e.message);console.error(e.message)});
  page.setDefaultTimeout(5000);
  await page.addInitScript(()=>{
    window.chrome=window.chrome||{};
    const events=new EventTarget();
    window.calls=[];window.level=100;window.material='liquid-glass';
    window.emit=data=>events.dispatchEvent(new MessageEvent('message',{data}));
    window.backdrop=()=>({version:1,type:'home-backdrop-state',transparency:level,material,error:''});
    let revision=0;
    window.appLanguage=language=>emit({
      version:1,type:'app-settings-state',revision:++revision,language,autostart:false,interfaceScale:75,dataDirectory:'D:\\Demo\\Data',
      busy:false,error:'',performanceSettings:{fullscreenBehavior:'pause',focusBehavior:'ignore',batteryBehavior:'ignore',
        powerSaverBehavior:'ignore',remoteDesktopBehavior:'pause',restartAfterLockScreen:false,
        displayPausePolicy:'per-display',algorithm:'grid'},update:{status:'idle',progress:0,version:''}});
    window.chrome.webview={
      addEventListener(...args){events.addEventListener(...args)},
      removeEventListener(...args){events.removeEventListener(...args)},
      postMessage(m){
        if(m.scope==='bongoCat'){
          const enabled=m.action==='enable';
          return setTimeout(()=>emit({version:1,type:'bongoCat-state',enabled,running:enabled,error:''}),5);
        }
        if(m.scope==='app-settings'&&m.action==='snapshot')return setTimeout(()=>appLanguage('zh-CN'),6);
        if(m.scope!=='homeBackdrop')return;
        calls.push(m);
        if(window.silent)return;
        const bad=window.fail;window.fail=false;
        if(m.action==='set'&&!bad){level=m.value;material=m.material;}
        const reply={...backdrop(),error:bad?'save':''};
        setTimeout(()=>emit(reply),window.delay||14);
      }
    };
  });
  await page.goto('https://lume.local/index.html');
  await page.waitForSelector('.DesktopTitle');
  assert.deepEqual(await page.locator('.home-surface [data-module]').evaluateAll(rows=>rows.map(row=>row.dataset.module)),
    ['dock','dynamicIsland','taskbar','systemGlass','widgets','icons','organizer','middleClose','mifi','link','clipboard','bongoCat']);
  assert.equal(await page.locator('.home-surface [role=switch]').count(),11);
  const pet=page.locator('[data-action="bongoCat-toggle"]');
  await pet.click();
  await page.waitForSelector('[data-action="bongoCat-toggle"][aria-checked=true]');
  await page.click('[data-home-filter=on]');assert.equal(await pet.isVisible(),true);
  await page.click('[data-home-filter=off]');assert.equal(await pet.isVisible(),false);
  await page.click('[data-home-filter=all]');await pet.click();
  await page.waitForSelector('[data-action="bongoCat-toggle"][aria-checked=false]');
  await page.fill('.SearchInput','Ctrl+V');await page.press('.SearchInput','Enter');
  await page.waitForSelector('.home-results [data-open=clipboard]');
  await page.click('.home-results [data-action=back]');await page.waitForSelector('.home-surface');
  const fill=()=>page.locator('#app').evaluate(el=>getComputedStyle(el).backgroundImage);
  const open=async()=>{
    await page.click('[data-titlebar-settings]');
    await page.click('button[data-settings-section="background"]');
    await page.waitForSelector('[data-settings-panel="background"] #home-transparency:enabled');
  };
  const close=async()=>{await page.click('[data-settings-back]');await page.waitForSelector('.DesktopTitle')};
  const number=page.locator('#home-transparency-number'), slider=page.locator('#home-transparency');
  const selected=()=>page.locator('[data-home-material][aria-pressed=true]').getAttribute('data-home-material');
  await open();
  assert.equal(await selected(),'liquid-glass');
  assert.equal(await slider.inputValue(),'100');
  assert.equal(await page.locator('[data-settings-panel="general"] [data-home-backdrop]').count(),0);
  assert.equal(await page.locator('[data-home-backdrop]').count(),1);
  assert.equal(await fill(),'none');
  assert.deepEqual(await page.evaluate(()=>calls),[{version:1,scope:'homeBackdrop',action:'snapshot'}]);
  assert(await page.locator('[data-settings-text="backdropPreview"]').isVisible());
  const range=await slider.boundingBox();
  await page.mouse.move(range.x+7,range.y+range.height/2);await page.mouse.down();
  await page.mouse.move(range.x+range.width*.36,range.y+range.height/2,{steps:14});
  assert((await number.inputValue())>=30&&await number.inputValue()<=40);
  assert.equal(await page.evaluate(()=>calls.length),1,'No writes during drag');
  await page.waitForTimeout(180);
  const live=await page.locator('.home-backdrop__preview').evaluate(el=>getComputedStyle(el,'::before').opacity);
  assert(Number(live)>.58&&Number(live)<.72);
  await page.mouse.up();await page.waitForTimeout(75);
  assert.equal(await page.evaluate(()=>calls.length),2,'Single write on release');
  await number.fill('40');await number.press('Enter');await page.waitForTimeout(80);
  assert.equal(await page.evaluate(()=>level),40);
  await page.screenshot({path:path.join(shots,'settings.png')});
  for(const name of ['acrylic','none','frosted-glass']){
    await page.click('[data-home-material="'+name+'"]');
    await page.waitForTimeout(80);
    assert.equal(await selected(),name);
    const texture=await page.locator('#app').evaluate(el=>getComputedStyle(el,'::before').backgroundImage);
    assert.equal(texture!=='none',name==='acrylic');
    assert.deepEqual(await page.evaluate(()=>calls.at(-1)),{version:1,scope:'homeBackdrop',action:'set',value:40,material:name});
  }
  await page.evaluate(()=>window.fail=true);
  await page.click('[data-home-material=acrylic]');
  await page.waitForSelector('.home-backdrop__error:not([hidden])');
  assert.equal(await selected(),'frosted-glass','Save failure reverts material');
  await page.click('[data-home-material=none]');
  await page.waitForSelector('.home-backdrop__error[hidden]',{state:'attached'});
  await number.fill('125');await number.press('Enter');assert.equal(await number.inputValue(),'40');
  await number.fill('75');await number.press('Escape');assert.equal(await number.inputValue(),'40');
  await page.evaluate(()=>window.fail=true);
  await number.fill('89');await number.press('Enter');
  await page.waitForSelector('.home-backdrop__error:not([hidden])');
  assert.equal(await number.inputValue(),'40','Save failure reverts value');
  await page.click('[data-home-reset]');await page.waitForTimeout(160);assert.equal(await slider.inputValue(),'100');
  assert.equal(await selected(),'liquid-glass');
  await page.evaluate(()=>window.delay=130);
  await page.evaluate(()=>{
    const s=document.querySelector('#home-transparency');
    for(const v of [10,44,80]){s.value=v;s.dispatchEvent(new Event('input',{bubbles:true}));s.dispatchEvent(new Event('change',{bubbles:true}));}
    document.querySelector('[data-home-material=none]').click();
  });
  await page.waitForTimeout(400);assert.equal(await slider.inputValue(),'80');assert.equal(await page.evaluate(()=>level),80);
  assert.equal(await selected(),'none');assert.equal(await page.evaluate(()=>material),'none');
  await page.evaluate(()=>window.delay=0);
  await close();
  // The titlebar drag area between the brand and controls has no foreground.
  const pixel=async()=>[...await sharp(await page.screenshot({omitBackground:true,clip:{x:640,y:22,width:1,height:1}})).ensureAlpha().raw().toBuffer()];
  const colors=[];
  for (const transparency of [0,50,100]){
    await page.evaluate(v=>{level=v;emit(backdrop())},transparency);
    await page.waitForTimeout(180);colors.push(await pixel());
    assert.equal(await fill(),'none');
    const css=await page.evaluate(()=>['#app','.Card','.DesktopTitle','[data-open]'].map(s=>getComputedStyle(document.querySelector(s)).opacity));
    assert.deepEqual(css,['1','1','1','1']);
    if(transparency===50)await page.screenshot({path:path.join(shots,'home.png')});
  }
  assert.deepEqual(colors[0],[18,18,18,255]);
  assert(Math.abs(colors[1][3]-128)<=2);
  assert.equal(colors[2][3],0);
  console.log('Manager RGBA at 0, 50, 100%',colors);
  await page.evaluate(()=>{emit({...backdrop(),transparency:101});emit({...backdrop(),transparency:25,extra:'reject'});emit({...backdrop(),material:'invalid',transparency:74});});
  assert.equal(await page.evaluate(()=>document.querySelector('#app').style.getPropertyValue('--home-transparency')),'100%');
  await page.evaluate(()=>{document.documentElement.dataset.uiTheme='light-blue';level=0;emit(backdrop());});
  await page.waitForTimeout(180);
  assert.deepEqual(await pixel(),[245,245,247,255]);
  await open();
  await page.evaluate(()=>{level=33;emit(backdrop());});
  await page.click('button[data-settings-section="general"]');
  await page.click('button[data-settings-section="background"]');
  assert.equal(await slider.inputValue(),'33');
  assert.equal(await selected(),'none');
  for(const [language,theme,width,height] of [['zh-TW','light-blue',960,650],['en','dark-violet',465,590],['zh-CN','dark-violet',452,650],['en','light-blue',1240,810]]){
    await page.setViewportSize({width,height});
    await page.evaluate(([l,t])=>{appLanguage(l);document.documentElement.dataset.uiTheme=t},[language,theme]);
    await slider.scrollIntoViewIfNeeded();
    const details=await page.locator('.home-backdrop').evaluate(el=>[el.closest('.application-settings').lang,el.querySelector('label[for=home-transparency]').textContent,[el,...el.querySelectorAll('.home-backdrop__header,.home-backdrop__body,.home-backdrop__materials,[data-home-material],.setting-range-controls,.setting-range-entry,.home-backdrop__preview')].filter(e=>e.scrollWidth>e.clientWidth+1).map(e=>e.className)]);
    assert.equal(details[0],language);
    assert.equal(details[1],{'en':'Background transparency','zh-TW':'背景透明度','zh-CN':'背景透明度'}[language]);
    assert.deepEqual(details[2],[],language+' '+width+' overflow');
    await page.screenshot({path:path.join(shots,language+'-'+width+'.png')});
  }
  await page.evaluate(()=>window.silent=true);await page.click('[data-home-reset]');
  await page.waitForSelector('[data-home-retry]:visible',{timeout:6000});assert.equal(await slider.inputValue(),'33');
  assert.equal(await selected(),'none');
  await page.evaluate(()=>window.silent=false);await page.click('[data-home-retry]');await page.waitForSelector('.home-backdrop__error[hidden]',{state:'attached'});
  assert.deepEqual(external,[]);assert.deepEqual(faults,[]);
  console.log('PASS: four materials, drag vs. commit, keyboard, rollback, queued changes, retry, native alpha, both themes, three languages and no network.');
 } finally {await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
