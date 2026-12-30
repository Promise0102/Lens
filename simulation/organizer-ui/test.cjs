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

 page.setDefaultTimeout(8000);
 await page.addInitScript(()=>{
   window.chrome=window.chrome||{};
   window.commands=[];
   const events=new EventTarget();
   window.hostPost=data=>events.dispatchEvent(new MessageEvent('message',{data:structuredClone(data)}));
   const uid=n=>'00000000-0000-4000-8000-'+String(n).padStart(12,'0');
   let next=5;
   window.rows=['AI','游戏','工作','日常'].map((title,i)=>({id:uid(i+1),title,hostId:uid(i+1),active:true,visible:true,count:[13,8,12,11][i],enabled:true,running:true}));
   window.selected=uid(1);window.enabled=true;
   const materials={[uid(1)]:'liquid-glass',[uid(3)]:'acrylic'};
   window.reply=(result='applied',error='')=>{
     for(const c of rows){c.enabled=enabled;c.running=enabled&&c.visible&&c.active;}
     const c=rows.find(c=>c.id===selected);
     const a={version:1,type:'organizer-state',enabled,running:enabled&&rows.some(c=>c.visible),locked:false,material:materials[c?.hostId]||'frosted-glass',width:420,height:392,materialStatus:c?'native-ready':'inactive',loadStatus:'loaded',result,error,saved:result==='applied'&&!error,
       title:c?.title??'',count:c?.count??0,instance:rows.indexOf(c)+1,instances:rows.length,selectedCollectionId:c?.id??'',iconScale:70,iconSpacing:8,showNames:true,collectNew:false,mode:'expanded',layout:'icons',
       collections:rows};
     hostPost(a);
   };
   window.chrome.webview={
    postMessage(m){
     if(m.scope==='systemGlass')setTimeout(()=>hostPost({version:1,type:'system-glass-state',enabled:false,material:3,start:true,explorer:true,notifications:true,settings:true,applied:0,unavailable:0,error:''}),12);
     if(m.scope==='link')setTimeout(()=>hostPost({version:1,type:'link-state',enabled:false,error:'',addresses:[],port:6779,codex:false,progress:[],watching:'',progressStatus:''}),12);
     if(typeof m==='string'&&m==='v1|ready'){setTimeout(()=>reply('snapshot'),40);return;}
     if(!(m.scope==='organizerWindows'||(typeof m==='string'&&m.startsWith('v1|organizer|'))))return;
     commands.push(m);
     if(window.fail){window.fail=false;setTimeout(()=>reply('applied','save'),35);return;}
     const row=rows.find(c=>c.id===m.id);
     if(typeof m==='string'){
       const [,scope,key,id,bytes]=m.split('|');
       if(key==='rename')rows.find(c=>c.id===id).title=new TextDecoder().decode(Uint8Array.from(bytes.match(/../g),p=>parseInt(p,16)));
       if(key==='enabled')window.enabled=id==='true'||id==='1';
       if(key==='material')materials[rows.find(c=>c.id===selected).hostId]=id;
     }else if(m.action==='create'){
       const id=uid(next++);rows.push({id,title:m.title,hostId:id,count:0,active:true,visible:true,enabled:true,running:true});window.selected=id;window.enabled=true;
     }else if(m.action==='select'){
       for(const c of rows)if(c.hostId===row.hostId)c.active=c===row;
       window.selected=row.id;
     }else if(m.action==='hide'||m.action==='show'){
       for(const c of rows)if(c.hostId===row.hostId)c.visible=m.action==='show';
       window.enabled=rows.some(c=>c.visible);
     }else if(m.action==='detach'){
       const old=row.hostId;
       const rest=rows.filter(c=>c.hostId===old&&row!==c);
       rest.forEach((c,i)=>{c.hostId=rest[0].id;c.active=i===0;});
       row.hostId=row.id;row.visible=true;row.active=true;window.selected=row.id;
     }else if(m.action==='remove'){
       window.rows=rows.filter(c=>c!==row);window.selected=window.rows[0]?.id??'';
       window.enabled=window.rows.some(c=>c.visible);
     }
     setTimeout(()=>reply(),35);
    },
    addEventListener(...args){events.addEventListener(...args)},removeEventListener(...args){events.removeEventListener(...args)}
   };
 });
 await page.goto('https://lume.local/index.html');
 const shot=async name=>{await page.waitForTimeout(260);await page.screenshot({path:path.join(__dirname,name+'.png'),timeout:15000})};
 const open='[data-open="organizer"]',back='[data-action="back"]',create='[data-org-cmd="new"]';
 const settle=async()=>{await page.waitForTimeout(115);await page.waitForSelector(create+':enabled')};
 const act=async selector=>{await page.click(selector);await settle()};
 const row=i=>'.org-window:nth-child('+i+')';
 await page.waitForSelector(open);
 await page.evaluate(()=>reply('snapshot'));
 assert.equal(await page.locator('[data-open]').count(),10);
 assert.equal(await page.locator(open).count(),1);
 await shot('home');
 await page.click('[data-open="widgets"]');assert.equal(await page.locator(open).count(),0);
 await page.click(back);await page.click(open);await settle();
 assert.equal(await page.locator('.org-window').count(),4);
 assert.deepEqual(await page.locator('.org-window strong').allTextContents(),['AI','游戏','工作','日常']);
 assert.equal(await page.locator('[data-action="organizer-collect-new"]').count(),0);
 assert.equal(await page.locator('[data-settings-instances="organizer"]').count(),0);
 assert.equal(await page.locator('.org-tabs button').count(),0);
 await shot('windows');
 await page.click('[data-tab="details"]');
 assert(!/默认分类|自动收纳|三个标签|「新增」/.test(await page.locator('.settings-details').innerText()));
 await page.click('[data-tab="settings"]');await settle();
 await page.evaluate(()=>{rows[1].hostId=rows[0].id;rows[1].active=false;reply('snapshot');});
 await page.waitForSelector('.org-tabs button');
 assert.equal(await page.locator('.org-window').count(),3);
 assert.equal(await page.locator('.org-tabs button').count(),2);
 await act('.org-tabs button:nth-child(2)');
 assert.equal(await page.locator('#organizer-title').innerText(),'游戏');
 await act('[data-org-cmd="detach"]');
 assert.equal(await page.locator('.org-window').count(),4);
 await act(row(2)+' [data-org-cmd="hide"]');
 assert.equal(await page.locator('[data-org-cmd="show"]').count(),1);
 await act(row(2)+' [data-org-cmd="show"]');
 assert.equal(await page.locator('[data-org-cmd="show"]').count(),0);
 await act(row(3)+' .org-pick');
 assert.equal(await page.locator('#organizer-title').innerText(),'工作');
 assert((await page.locator('#organizer-material').innerText()).includes('亚克力'));
 await page.click(create);
 await page.fill('[data-org-name]','开发工具');
 await page.press('[data-org-name]','Enter');await settle();
 assert.equal(await page.locator('.org-window').count(),5);
 assert.equal(await page.locator('#organizer-title').innerText(),'开发工具');
 await page.click('[data-org-cmd="edit"]');
 await page.fill('[data-organizer-title-input]','设计工具 <b>图标</b>');await page.press('[data-organizer-title-input]','Enter');await settle();
 assert.equal(await page.locator('#organizer-title').innerText(),'设计工具 <b>图标</b>');
 assert.equal(await page.locator('#organizer-title b, .org-window b').count(),0);
 await page.click('[data-org-cmd="remove"]');
 await page.click('[data-org-cmd="cancelRemove"]');
 assert.equal(await page.locator('.org-window').count(),5);
 await page.click('[data-org-cmd="remove"]');await act('[data-org-cmd="confirmRemove"]');
 assert.equal(await page.locator('.org-window').count(),4);
 await page.click(create);
 await page.fill('[data-org-name]','常用资料');
 await page.evaluate(()=>{window.fail=true});
 await page.press('[data-org-name]','Enter');await settle();
 assert(await page.locator('[data-org-name]').isVisible());
 assert.equal(await page.locator('[data-org-name]').inputValue(),'常用资料');
 await page.press('[data-org-name]','Enter');await settle();
 assert.equal(await page.locator('.org-window').count(),5);
 await page.click(back);await page.waitForSelector(open);
 await page.fill('.SearchInput','图标收纳');await page.press('.SearchInput','Enter');await page.waitForSelector(open);
 assert.equal(await page.locator('[data-open]').count(),1);
 await page.click(open);await settle();
 await page.click(back);await page.waitForSelector('.DesktopTitle');
 assert.equal(await page.locator('.DesktopTitle').innerText(),'搜索结果');
 await page.click(back);
 await page.evaluate(()=>hostPost({version:1,type:'navigate',page:'organizer'}));await settle();
 await page.click(back);await page.waitForSelector(open);
 await page.click(open);await settle();
 assert.equal(await page.locator('.org-window').count(),5);
 await page.evaluate(()=>{window.rows=rows.slice(0,1);window.selected=rows[0].id;reply('snapshot');});
 await act('[data-org-cmd="hide"]');
 assert.equal(await page.locator('.org-window').count(),1);
 assert.equal(await page.locator('[data-org-cmd="show"]').count(),1);
 await act('[data-org-cmd="show"]');
 await page.click('[data-org-cmd="remove"]');await page.click('[data-org-cmd="confirmRemove"]');
 await page.waitForSelector('[data-org-empty]:visible');
 assert.equal(await page.locator('.org-window').count(),0);
 assert.equal(await page.locator('.org-chosen:visible,#organizer-material:visible,[data-action="organizer-reset"]:visible,[data-glass-settings]:visible').count(),0);
 await shot('empty');
 await page.click(back);await page.waitForSelector(open);
 assert.equal(await page.getAttribute('[data-action="organizer-toggle"]','aria-checked'),'false');
 const previousCalls=await page.evaluate(()=>commands.length);
 await page.click('[data-action="organizer-toggle"]');
 await page.waitForSelector('[data-org-name]:focus');
 assert.equal(await page.evaluate(()=>commands.length),previousCalls);
 await page.fill('[data-org-name]','  ');await page.press('[data-org-name]','Enter');
 assert.equal(await page.evaluate(()=>commands.length),previousCalls);
 await page.fill('[data-org-name]','桌面');await page.press('[data-org-name]','Enter');await settle();
 assert.deepEqual(await page.locator('.org-window strong').allTextContents(),['桌面']);
 assert.equal(await page.locator('[data-org-name]:visible').count(),0);
 assert.equal(await page.locator('#organizer-material:visible').count(),1);
 await page.evaluate(()=>{window.rows=['AI','游戏','工作','日常'].map((title,i)=>{
   const id='00000000-0000-4000-8000-'+String(i+1).padStart(12,'0');
   return {id,title,hostId:id,active:true,enabled:true,running:true,visible:true,count:3+i};
 });window.selected=rows[0].id;reply('snapshot');});
 for (const [language,theme,w,h] of [['zh-CN','dark-violet',452,560],['zh-TW','light-blue',940,720],['en','dark-violet',490,600],['en','light-blue',1360,810]]){
   await page.setViewportSize({width:w,height:h});
   await page.evaluate(async ([lang,theme])=>{
    const {setLanguage}=await import('./localization.js');
    setLanguage(lang);document.documentElement.lang=lang;document.documentElement.dataset.uiTheme=theme;
    hostPost({version:1,type:'navigate',page:'organizer'});
   },[language,theme]);await settle();
   await shot(language+'-'+w);
   const info=await page.evaluate(()=>{
    const body=document.querySelector('.settings-body'),board=document.querySelector('.org-board');
    return {width:body.clientWidth,scroll:body.scrollWidth,board:board.clientWidth,boardScroll:board.scrollWidth};
   });
   assert(info.scroll<=info.width+1&&info.boardScroll<=info.board+1,JSON.stringify(info));
 }
 const protocol=await page.evaluate(async()=>{
  const {createBridge,validHostMessage}=await import('./bridge.js');
  const glass={version:1,type:'system-glass-state',enabled:true,material:3,start:false,explorer:true,notifications:false,settings:true,applied:2,unavailable:0,error:''};
  for(const explorerStatus of ['off','frame','pending','active','missing','failed','conflict']){
   if(!validHostMessage({...glass,explorerStatus,explorerMode:'lite',explorerOpacity:45}))throw Error('New glass status rejected');
  }
  for(const glassStatus of ['off','pending','active','missing','failed','conflict']){
   if(!validHostMessage({...glass,glassStatus,shellStyle:'liquid'}))throw Error('Glass state rejected');
  }
  if(validHostMessage({...glass,glassStatus:'frame'})||validHostMessage({...glass,shellStyle:'invalid'}))throw Error('Unrecognized values accepted');
  if(!validHostMessage(glass)||validHostMessage({...glass,explorerStatus:'other'})||validHostMessage({...glass,explorerMode:'other'})||validHostMessage({...glass,explorerOpacity:101}))throw Error('Glass validation failed');
  const out=[];const b=createBridge({postMessage:v=>out.push(v)});
  return [b.localFeature('organizerWindows','remove',{id:'default'}),b.localFeature('organizerWindows','select',{id:'1234'}),b.localFeature('organizerWindows','create',{title:'x'.repeat(81)}),
   b.localFeature('organizerWindows','create',{title:'new'}),b.localFeature('systemGlass','set',{key:'explorerMode',value:'frost'}),
   b.localFeature('systemGlass','set',{key:'explorerOpacity',value:44}),b.localFeature('systemGlass','set',{key:'explorerOpacity',value:45}),
   ...['liquid','clear','soft','invalid'].map(value=>b.localFeature('systemGlass','set',{key:'shellStyle',value}))];
 });
 assert.deepEqual(protocol,[false,false,false,true,true,false,true,true,true,true,false]);
 assert.equal(external.length,0,JSON.stringify(external));assert.equal(errors.length,0,JSON.stringify(errors));
 console.log('PASS four custom windows only, hide/show last, remove last, empty-to-create, names preserved, navigation, detach, per-window material, rename, rollback, glass protocol, themes and languages; no external requests.');
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});
