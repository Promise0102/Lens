import test from 'node:test';
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {existsSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {homedir} from 'node:os';
import path from 'node:path';

// Local WebView mock only. All requests resolve to the UI source or are blocked.
const playwright=process.env.LUME_PLAYWRIGHT_DIR ||
  path.join(homedir(),'.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
test('全屏桌面渲染开关独立于未启用的动态壁纸预设',{
  skip:!existsSync(playwright)||process.env.LUME_UI_BROWSER_TESTS!=='1',
},async()=>{
  const {chromium}=createRequire(import.meta.url)(playwright);
  const ui=fileURLToPath(new URL('../',import.meta.url));
  const browser=await chromium.launch({channel:'msedge',headless:true,args:['--disable-background-networking','--no-first-run']});
  try{
    const context=await browser.newContext({serviceWorkers:'block',reducedMotion:'reduce'});
    const mime={'.html':'text/html','.css':'text/css','.js':'text/javascript','.woff2':'font/woff2','.png':'image/png','.svg':'image/svg+xml','.json':'application/json'};
    await context.route('**/*',route=>{
      const url=new URL(route.request().url()),file=path.resolve(ui,'.'+decodeURIComponent(url.pathname));
      return url.origin==='https://lume.local'&&file.startsWith(ui)&&existsSync(file)?
        route.fulfill({status:200,path:file,contentType:mime[path.extname(file)]||'application/octet-stream'}):route.abort();
    });
    const page=await context.newPage();
    page.setDefaultTimeout(5000);
    await page.addInitScript(()=>{
      const bus=new EventTarget();
      window.updates=[];
      const prefs={fullscreenBehavior:'pause',focusBehavior:'ignore',batteryBehavior:'pause',
        powerSaverBehavior:'ignore',remoteDesktopBehavior:'ignore',restartAfterLockScreen:false,
        displayPausePolicy:'per-display',algorithm:'grid'};
      let revision=0;
      window.snapshot=(language='zh-CN')=>bus.dispatchEvent(new MessageEvent('message',{data:{
        version:1,type:'app-settings-state',language,revision:++revision,autostart:false,interfaceScale:75,
        performanceSettings:{...prefs},error:'',busy:false,update:{status:'idle',version:'',progress:0},
      }}));
      window.chrome=window.chrome||{};
      window.chrome.webview={
        addEventListener(...args){bus.addEventListener(...args);},
        removeEventListener(...args){bus.removeEventListener(...args);},
        postMessage(message){
          if(message.scope!=='app-settings')return;
          if(message.action==='performanceSettings'){
            window.updates.push(message.value);
            Object.assign(prefs,message.value);
          }
          queueMicrotask(()=>window.snapshot());
        },
      };
    });
    await page.goto('https://lume.local/index.html');
    await page.locator('[data-titlebar-settings]').click();
    await page.locator('button[data-settings-section="performance"]').click();
    const panel=page.locator('[data-settings-panel="performance"]');
    const trigger=panel.getByRole('combobox',{name:'其他应用全屏时'});
    await trigger.waitFor({state:'visible'});
    assert.equal((await trigger.innerText()).trim(),'暂停桌面渲染');
    assert.match(await panel.locator('#lens-fullscreen-hint').innerText(),/SnowShot.*普通窗口/);
    assert.match(await panel.locator('[data-settings-text="performanceDescription"]').innerText(),/暂不生效/);
    await trigger.click();
    await page.getByRole('option',{name:'保持桌面渲染'}).click();
    const updates=await page.evaluate(()=>window.updates);
    assert.equal(updates.length,1);
    assert.equal(updates[0].fullscreenBehavior,'ignore');
    assert.equal(updates[0].batteryBehavior,'pause');
    assert.equal(updates[0].focusBehavior,'ignore');
    assert.equal((await trigger.innerText()).trim(),'保持桌面渲染');
    assert.equal((await panel.getByRole('combobox',{name:'使用电池供电时'}).innerText()).trim(),'暂停壁纸');
    await page.setViewportSize({width:460,height:640});
    for(const lang of ['zh-CN','zh-TW','en']){
      await page.evaluate(language=>window.snapshot(language),lang);
      assert.equal(await panel.evaluate(e=>e.scrollWidth<=e.clientWidth+1),true,lang);
      assert.match(await panel.locator('#lens-fullscreen-hint').innerText(),/SnowShot/);
    }
    assert.equal((await panel.getByRole('combobox',{name:'When another app is fullscreen'}).innerText()).trim(),
      'Keep rendering the desktop');
  }finally{await browser.close();}
});
