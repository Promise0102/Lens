const {chromium}=require('playwright'),sharp=require('sharp'),assert=require('node:assert/strict'),path=require('node:path'),fs=require('node:fs');
const ui=path.resolve(__dirname,'../../Lumedesktop-1.1.7',process.argv.includes('--built')?'build-artifacts/native-rebuild/release/ui':'native-rebuild/ui');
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
    window.calls=[];window.level=0;
    window.emit=data=>events.dispatchEvent(new MessageEvent('message',{data}));
    window.backdrop=()=>({version:1,type:'home-backdrop-state',transparency:level,error:''});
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
        if(m.scope==='app-settings'&&m.action==='snapshot')return setTimeout(()=>appLanguage('zh-CN'),6);
        if(m.scope!=='homeBackdrop')return;
        calls.push(m);
        if(window.silent)return;
        const bad=window.fail;window.fail=false;
        if(m.action==='set'&&!bad)level=m.value;
        const reply={...backdrop(),error:bad?'save':''};
        setTimeout(()=>emit(reply),window.delay||14);
      }
    };
  });
  await page.goto('https://lume.local/index.html');
  await page.waitForSelector('.DesktopTitle');
  const image=await page.evaluate(()=>{
    const c=document.createElement('canvas');c.width=1280;c.height=720;
    const g=c.getContext('2d'),gradient=g.createLinearGradient(0,720,1000,60);
    gradient.addColorStop(0,'#255c9c');gradient.addColorStop(.35,'#8e9bea');gradient.addColorStop(.65,'#d68ab6');gradient.addColorStop(1,'#fcbd7b');
    g.fillStyle=gradient;g.fillRect(0,0,1280,720);
    for(let n=0;n<5;n++){
     g.beginPath();g.moveTo(0,150+80*n);g.bezierCurveTo(400,20+90*n,740,710-55*n,1280,175+87*n);
     g.lineTo(1280,720);g.lineTo(0,720);g.closePath();g.fillStyle=['#b48cca','#936fbb','#7c60ac','#533f8c','#292557'][n];g.fill();
    }
    return c.toDataURL('image/jpeg').split(',')[1];
  });
  const open=async()=>{await page.click('[data-titlebar-settings]');await page.waitForSelector('#home-transparency:enabled')};
  const close=async()=>{await page.click('[data-settings-back]');await page.waitForSelector('.DesktopTitle')};
  const number=page.locator('#home-transparency-number'), slider=page.locator('#home-transparency');
  await open();
  assert.equal(await slider.inputValue(),'0');
  assert.equal(await page.locator('[data-settings-text="backdropSample"]').isVisible(),true);
  assert.deepEqual(await page.evaluate(()=>calls),[{version:1,scope:'homeBackdrop',action:'snapshot'}]);
  await page.evaluate(jpeg=>emit({version:1,type:'desktop-still',jpeg}),image);
  await page.waitForSelector('#app.has-still');
  assert(await page.locator('[data-settings-text="backdropPreview"]').isVisible());
  const range=await slider.boundingBox();
  await page.mouse.move(range.x+7,range.y+range.height/2);await page.mouse.down();
  await page.mouse.move(range.x+range.width*.36,range.y+range.height/2,{steps:14});
  assert((await number.inputValue())>=30&&await number.inputValue()<=40);
  assert.equal(await page.evaluate(()=>calls.length),1,'No writes during drag');
  const live=await page.locator('.home-backdrop__preview').evaluate(el=>getComputedStyle(el,'::before').opacity);
  assert(Number(live)>.58&&Number(live)<.72);
  await page.mouse.up();await page.waitForTimeout(75);
  assert.equal(await page.evaluate(()=>calls.length),2,'Single write on release');
  await number.fill('40');await number.press('Enter');await page.waitForTimeout(80);
  assert.equal(await page.evaluate(()=>level),40);
  await page.screenshot({path:path.join(__dirname,'settings.png')});
  await number.fill('125');await number.press('Enter');assert.equal(await number.inputValue(),'40');
  await number.fill('75');await number.press('Escape');assert.equal(await number.inputValue(),'40');
  await page.evaluate(()=>window.fail=true);
  await number.fill('89');await number.press('Enter');
  await page.waitForSelector('.home-backdrop__error:not([hidden])');
  assert.equal(await number.inputValue(),'40','Save failure reverts value');
  await page.click('[data-home-reset]');await page.waitForTimeout(100);assert.equal(await slider.inputValue(),'0');
  await page.evaluate(()=>window.delay=130);
  await page.evaluate(()=>{const s=document.querySelector('#home-transparency');for(const v of [10,44,80]){s.value=v;s.dispatchEvent(new Event('input',{bubbles:true}));s.dispatchEvent(new Event('change',{bubbles:true}));}});
  await page.waitForTimeout(400);assert.equal(await slider.inputValue(),'80');assert.equal(await page.evaluate(()=>level),80);
  await page.evaluate(()=>window.delay=0);
  await close();
  const pixel=async()=>[...await sharp(await page.screenshot({clip:{x:1198,y:560,width:1,height:1}})).removeAlpha().raw().toBuffer()];
  const colors=[];
  for (const transparency of [0,50,100]){
    await page.evaluate(v=>{level=v;emit(backdrop())},transparency);
    await page.waitForTimeout(120);colors.push(await pixel());
    const css=await page.evaluate(()=>['#app','.Card','.DesktopTitle','[data-open]'].map(s=>getComputedStyle(document.querySelector(s)).opacity));
    assert.deepEqual(css,['1','1','1','1']);
    if(transparency===50)await page.screenshot({path:path.join(__dirname,'home.png')});
  }
  assert.deepEqual(colors[2],[18,18,18]);
  assert(colors[0].some((c,i)=>Math.abs(c-colors[2][i])>20));
  assert(colors[1].every((c,i)=>Math.abs(c-(colors[0][i]+colors[2][i])/2)<=2));
  console.log('Home background RGB at 0, 50, 100%',colors);
  await page.evaluate(()=>{emit({...backdrop(),transparency:101});emit({...backdrop(),transparency:25,extra:'reject'});});
  assert.equal(await page.evaluate(()=>document.querySelector('#app').style.getPropertyValue('--home-transparency')),'100%');
  await page.evaluate(()=>document.documentElement.dataset.uiTheme='light-blue');
  assert.equal(await page.evaluate(()=>getComputedStyle(document.querySelector('#app')).backgroundImage),'none');
  assert.equal(await page.evaluate(()=>getComputedStyle(document.querySelector('#app')).backgroundColor),'rgb(245, 245, 247)');
  assert((await pixel()).every((c,i)=>Math.abs(c-[245,245,247][i])<=2));
  await open();
  await page.evaluate(()=>{level=33;emit(backdrop());});
  await page.evaluate(()=>emit({version:1,type:'desktop-still',jpeg:''}));
  await page.waitForSelector('#app:not(.has-still)');
  for(const [language,theme,width,height] of [['zh-TW','light-blue',960,650],['en','dark-violet',465,590],['zh-CN','dark-violet',452,650],['en','light-blue',1240,810]]){
    await page.setViewportSize({width,height});
    await page.evaluate(([l,t])=>{appLanguage(l);document.documentElement.dataset.uiTheme=t},[language,theme]);
    await slider.scrollIntoViewIfNeeded();
    const details=await page.locator('.home-backdrop').evaluate(el=>[el.closest('.application-settings').lang,el.querySelector('.application-settings__label').textContent,[el,...el.querySelectorAll('.home-backdrop__header,.home-backdrop__body,.setting-range-controls,.setting-range-entry,.home-backdrop__preview')].filter(e=>e.scrollWidth>e.clientWidth+1).map(e=>e.className)]);
    assert.equal(details[0],language);
    assert.equal(details[1],{'en':'Home background transparency','zh-TW':'主頁背景透明度','zh-CN':'主页背景透明度'}[language]);
    assert.deepEqual(details[2],[],language+' '+width+' overflow');
    await page.screenshot({path:path.join(__dirname,language+'-'+width+'.png')});
  }
  await page.evaluate(()=>window.silent=true);await page.click('[data-home-reset]');
  await page.waitForSelector('[data-home-retry]:visible',{timeout:6000});assert.equal(await slider.inputValue(),'33');
  await page.evaluate(()=>window.silent=false);await page.click('[data-home-retry]');await page.waitForSelector('.home-backdrop__error[hidden]',{state:'attached'});
  assert.deepEqual(external,[]);assert.deepEqual(faults,[]);
  console.log('PASS: scalar-only messages, drag vs. commit, keyboard, rollback, queued changes, retry, both themes, three languages, fallback and no network.');
 } finally {await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
