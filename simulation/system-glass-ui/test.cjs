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
 page.setDefaultTimeout(18000);
 await page.addInitScript(()=>{
   window.chrome=window.chrome||{};
   const calls=window.calls=[],events=new EventTarget();
   const base={version:1,type:'system-glass-state',enabled:false,material:3,start:true,explorer:true,notifications:true,settings:true,search:true,quickSettings:true,applied:0,unavailable:0,explorerMode:'zen',explorerOpacity:77,explorerStatus:'off',glassStatus:'off',shellStyle:'zen',error:''};
   window.mock={...base};
   window.hostPost=data=>events.dispatchEvent(new MessageEvent('message',{data}));
   window.chrome.webview={
     postMessage(m){
       if(m.scope!=='systemGlass')return;
       calls.push(m);
       if(window.silent)return;
       if(window.fail){window.fail=false;setTimeout(()=>hostPost({...mock,error:'save'}),10);return;}
       if(m.action==='set')mock[m.key]=m.value;
       else if(m.action==='zen')Object.assign(mock,{explorerMode:'zen',shellStyle:'zen',explorerOpacity:77});
       else if(m.action==='reset')mock={...base};
       mock.explorerStatus=!mock.enabled||!mock.explorer?'off':mock.explorerMode==='frame'?'frame':'active';
       const shellMask=Number(mock.settings)*8+Number(mock.notifications)*4+Number(mock.start)+Number(mock.search)*16+Number(mock.quickSettings)*32;
       mock.applied=mock.enabled?shellMask+Number(mock.explorer)*2:0;
       mock.glassStatus=mock.enabled&&(shellMask||mock.explorerStatus==='active')?'active':'off';
       mock.unavailable=0;
       setTimeout(()=>hostPost({...mock}),12);
     },
     addEventListener(...args){events.addEventListener(...args)},removeEventListener(...args){events.removeEventListener(...args)}
   };
 });
 await page.goto('https://lume.local/index.html');
 const top='[data-action="systemGlass-toggle"]',open='[data-open="systemGlass"]',refresh='[data-sg-command="snapshot"]';
 const settled=()=>page.waitForSelector('.sg-content[aria-busy="false"]');
 await page.waitForSelector(top+':enabled');
 assert.equal(await page.locator('[data-open]').count(),11);
 assert.equal(await page.getAttribute(top,'aria-checked'),'false');
 assert(!requests.some(it=>it.includes('system-glass')));
 await page.screenshot({path:path.join(__dirname,'home.png')});
 await page.click(top);await page.waitForSelector(top+'[aria-checked="true"]:enabled');
 await page.click(open);await settled();
 assert.equal(await page.locator('.sg-target').count(),6);
 await page.waitForFunction(()=>document.querySelector('.sg-sample')?.offsetWidth>50);
 const stateOf=key=>page.locator('#sg-'+key).innerText();
 const isOn=key=>page.getAttribute('[data-action="sg-'+key+'"]','aria-checked');
 const shellButton=style=>'[data-sg-shell="'+style+'"]';
 const chooseShell=async style=>{
   await page.click(shellButton(style));await settled();
   assert.equal(await page.getAttribute(shellButton(style),'aria-pressed'),'true');
   assert.deepEqual(await page.evaluate(()=>calls.at(-1)),{version:1,scope:'systemGlass',action:'set',key:'shellStyle',value:style});
 };
 assert.equal(await page.locator('[data-sg-engine]').innerText(),'Windhawk 引擎已启动');
 const keys=['explorer','start','search','settings','notifications','quickSettings'];
 assert(await page.locator('.sg-target').evaluateAll(rows=>rows.every(x=>x.getBoundingClientRect().bottom<innerHeight/2)));
 for(const key of keys){
   assert.equal(await stateOf(key),'主题模块已启用');
   assert(await page.locator('[data-action="sg-'+key+'"]').isEnabled());
   assert.equal(await isOn(key),'true');
 }
 const slider=page.locator('[data-sg-opacity]');
 const mode=val=>'[data-sg-mode="'+val+'"]';
 const sample=async()=>page.locator('.sg-sample').evaluate(el=>[getComputedStyle(el).backgroundColor,getComputedStyle(el).color].join(' '));
 const setMode=async val=>{await page.click(mode(val));await settled();assert.equal(await page.getAttribute(mode(val),'aria-pressed'),'true')};
 assert.equal(await slider.inputValue(),'77');
 assert.equal(await page.getAttribute(mode('zen'),'aria-pressed'),'true');
 assert.equal(await page.locator('.sg-files i').count(),5);
 await page.screenshot({path:path.join(__dirname,'system-glass.png')});
 const original=await sample();
 assert(!await page.locator('.sg-frame').isVisible());
 assert.equal(await page.getAttribute(shellButton('zen'),'aria-pressed'),'true');
 const shellAppearance=()=>page.locator('.sg-quick-preview').evaluate(el=>getComputedStyle(el).backdropFilter);
 const variants=new Set();
 for(const style of ['clear','soft','liquid','zen']){
   await chooseShell(style);
   variants.add(await shellAppearance());
   assert.equal(await sample(),original);
 }
 assert.equal(variants.size,4);
 for(const key of keys){
   const button='[data-action="sg-'+key+'"]';
   await page.click(button);await settled();
   assert.deepEqual(await page.evaluate(()=>calls.at(-1)),{version:1,scope:'systemGlass',action:'set',key,value:false});
   assert.equal(await isOn(key),'false');
   assert.equal(await stateOf(key),'已关闭');
   for(const sibling of keys.filter(x=>x!==key)){
     assert.equal(await isOn(sibling),'true');
     assert.equal(await stateOf(sibling),'主题模块已启用');
   }
   await page.click(button);await settled();assert.equal(await isOn(key),'true');
 }
 await page.evaluate(()=>{window.fail=true});
 await page.click('[data-action="sg-notifications"]');await settled();
 assert.equal(await isOn('notifications'),'true');
 assert(await page.locator('.sg-alert').isVisible());
 await page.click(refresh);await settled();
 assert(!await page.locator('.sg-alert').isVisible());
 const count=await page.evaluate(()=>calls.length);
 const r=await slider.boundingBox();
 await page.mouse.move(r.x+r.width*.5,r.y+r.height*.5);
 await page.mouse.down();
 await page.mouse.move(r.x+r.width*.85,r.y+r.height*.5,{steps:14});
 assert.equal(await page.evaluate(()=>calls.length),count);
 assert.notEqual(await sample(),original);
 const next=Number(await slider.inputValue());
 assert(next>80);
 assert.equal(await page.locator('[data-sg-value]').textContent(),next+'%');
 await page.mouse.up();await settled();
 assert.equal(await page.evaluate(()=>calls.length),count+1);
 assert.deepEqual(await page.evaluate(()=>calls.at(-1)),{version:1,scope:'systemGlass',action:'set',key:'explorerOpacity',value:next});
 const after=await sample();
 await page.evaluate(()=>{window.fail=true});
 await slider.press('Home');await settled();
 assert.equal(await slider.inputValue(),String(next));
 assert.equal(await sample(),after);
 assert(await page.locator('.sg-alert').isVisible());
 await slider.press('End');await settled();
 assert.equal(await slider.inputValue(),'100');
 await setMode('lite');assert.notEqual(await sample(),after);
 await page.screenshot({path:path.join(__dirname,'explorer-lite.png')});
 await slider.press('Home');await settled();
 assert.equal(await slider.inputValue(),'45');
 await setMode('frame');
 assert(!await slider.isVisible()&&await slider.isDisabled());
 assert.equal(await stateOf('explorer'),'系统已接受框架材质');
 assert(await page.locator('.sg-frame').isVisible());
 const frameSample=await sample();
 await chooseShell('clear');assert.equal(await sample(),frameSample);
 await page.screenshot({path:path.join(__dirname,'explorer-frame.png')});
 for(const mat of [2,4,3]){
   const btn='[data-sg-material="'+mat+'"]';
   await page.click(btn);await settled();
   assert.equal(await page.getAttribute(btn,'aria-pressed'),'true');
   assert.equal(await page.getAttribute(shellButton('clear'),'aria-pressed'),'true');
 }
 await setMode('frost');assert(await slider.isVisible());
 assert.equal(await slider.inputValue(),'45');
 assert(!await page.locator('.sg-frame').isVisible());
 for(const [state,message,engine] of [
  ['pending','正在加载模块','正在配置 Windhawk'],['missing','未找到主题组件','未找到 Windhawk 组件'],
  ['failed','模块加载失败','Windhawk 加载失败'],['conflict','美化模块冲突','检测到模块冲突'],
  ['off','模块未启动','Windhawk 未启动'],['active','主题模块已启用','Windhawk 引擎已启动']]){
  await page.evaluate(value=>hostPost({...mock,applied:value==='active'?63:0,explorerStatus:value,glassStatus:value}),state);
  for(const key of keys)assert.equal(await stateOf(key),message);
  assert.equal(await page.locator('[data-sg-engine]').innerText(),engine);
 }
 await page.evaluate(()=>hostPost({...mock,applied:3,unavailable:4}));
 assert.equal(await stateOf('start'),'主题模块已启用');
 assert.equal(await stateOf('settings'),'等待模块启用');
 assert.equal(await stateOf('notifications'),'模块未能启用');
 await page.evaluate(()=>hostPost({...mock,applied:2,unavailable:13,glassStatus:'conflict'}));
 assert.equal(await stateOf('explorer'),'主题模块已启用');
 assert.equal(await stateOf('notifications'),'美化模块冲突');
 await page.screenshot({path:path.join(__dirname,'modules-conflict.png')});
 await page.evaluate(()=>{const legacy={...mock,applied:11,notifications:false};delete legacy.quickSettings;delete legacy.search;delete legacy.explorerOpacity;delete legacy.explorerMode;delete legacy.explorerStatus;delete legacy.shellStyle;delete legacy.glassStatus;hostPost(legacy)});
 assert.equal(await isOn('quickSettings'),'false');
 assert.equal(await isOn('search'),'true');
 assert.equal(await page.getAttribute(mode('zen'),'aria-pressed'),'true');
 assert.equal(await slider.inputValue(),'77');
 assert.equal(await page.getAttribute(shellButton('zen'),'aria-pressed'),'true');
 assert.equal(await stateOf('explorer'),'等待状态刷新');
 await page.click(refresh);await settled();
 await page.evaluate(()=>{window.fail=true});
 await page.click(shellButton('soft'));await settled();
 assert.equal(await page.getAttribute(shellButton('clear'),'aria-pressed'),'true');
 assert(await page.locator('.sg-alert').isVisible());
 await page.click('[data-action="sg-search"]');await settled();
 await page.click('[data-action="sg-notifications"]');await settled();
 await page.click('[data-sg-command="zen"]');await settled();
 assert.deepEqual(await page.evaluate(()=>calls.at(-1)),{version:1,scope:'systemGlass',action:'zen'});
 assert.equal(await page.getAttribute(mode('zen'),'aria-pressed'),'true');
 assert.equal(await slider.inputValue(),'77');
 assert.equal(await page.getAttribute(shellButton('zen'),'aria-pressed'),'true');
 for(const key of keys)assert.equal(await isOn(key),String(!['search','notifications'].includes(key)));
 assert.equal(await page.getAttribute(top,'aria-checked'),'true');
 await page.click('[data-sg-command="reset"]');await settled();
 assert.equal(await page.getAttribute(top,'aria-checked'),'false');
 assert.equal(await page.locator('#sg-explorer').innerText(),'随总开关启用');
 await page.click(refresh);await settled();assert.equal(await page.evaluate(()=>calls.at(-1).action),'snapshot');
 assert(await page.evaluate(async()=>{
    const {validHostMessage,createBridge}=await import('./bridge.js'), bridge=createBridge({postMessage(){throw Error('no wire')}});
    let count=0;const b=createBridge({postMessage(){count++}});
    const bad=[{glassStatus:'unknown'},{shellStyle:'invalid'},{explorerOpacity:44},{explorerOpacity:101},{explorerOpacity:50.1},{explorerMode:'hack'},{explorerStatus:'ok'},{material:0},{enabled:1},{search:1},{quickSettings:'false'},{applied:64},{unavailable:-1},{unavailable:64},{error:'io'},{menu:true},{version:3}];
    return validHostMessage(mock)&&bad.every(e=>!validHostMessage({...mock,...e}))&&
      !b.localFeature('systemGlass','set',{key:'start',value:'true'})&&
      !b.localFeature('systemGlass','set',{key:'menu',value:true})&&
      !b.localFeature('systemGlass','set',{key:'material',value:5})&&
      !b.localFeature('systemGlass','set',{key:'shellStyle',value:'frame'})&&
      !b.localFeature('systemGlass','set',{key:'explorerMode',value:'liquid'})&&
      !b.localFeature('systemGlass','set',{key:'explorerOpacity',value:44})&&
      !b.localFeature('systemGlass','set',{key:'explorerOpacity',value:101})&&
      !b.localFeature('systemGlass','snapshot',{extra:1})&&
      !b.localFeature('systemGlass','zen',{value:true})&&
      !bridge.localFeature('systemGlass','snapshot')&&!count;
 }));
 await page.click('[data-action="back"]');
 await page.fill('.SearchInput','系统玻璃');await page.press('.SearchInput','Enter');
 assert.equal(await page.locator('[data-open]').count(),1);
 await page.click(open);await settled();
 for (const [language,theme,w,h] of [['zh-CN','dark-violet',468,460],['zh-TW','light-blue',920,620],['en','dark-violet',452,625],['en','light-blue',1180,770]]){
    await page.setViewportSize({width:w,height:h});
    await page.click('[data-action="back"]');
    await page.evaluate(async([language,theme])=>{(await import('./localization.js')).setLanguage(language);document.documentElement.dataset.uiTheme=theme},[language,theme]);
    await page.click(open);await settled();
    const overflow=await page.evaluate(()=>Array.from(document.querySelectorAll('.sg-scroll,.sg-content,.sg-panel,.sg-target,.sg-action,.sg-materials,.sg-trans,.sg-preview,.sg-sample,.sg-shell-options,.sg-status-line')).filter(el=>el.scrollWidth>el.clientWidth+1).map(el=>el.className));
    assert.deepEqual(overflow,[],language+w);
    await page.screenshot({path:path.join(__dirname,'glass-'+language+w+'.png')});
    if (w<500){
     await page.locator('[data-sg-shell="soft"]').scrollIntoViewIfNeeded();
     await page.screenshot({path:path.join(__dirname,'glass-targets-'+language+w+'.png')});
    }
    await page.click('[data-action="sg-settings"]');await settled();
 }
 await page.evaluate(()=>{window.silent=true});await page.click(refresh);
 await page.waitForSelector('.sg-alert:not([hidden])',{timeout:5600});
 assert(await page.locator(refresh).isEnabled());
 assert(await page.locator(top).isDisabled());
 await page.evaluate(()=>{window.silent=false});await page.click(refresh);await settled();
 assert(await page.locator(top).isEnabled());
 assert.deepEqual(errors,[]);assert.deepEqual(external,[]);
 console.log('PASS. Lazy panel, eleven cards, master, all materials, four Explorer modes, single write on release, six independent switches, Zen preset preserves six selections, legacy flags, per-target status masks, save rollback, protocol validation, search, reset, refresh, timeout/recovery, three languages, two themes, narrow windows.',await page.evaluate(()=>calls.length),'messages. No external requests.');
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
