// Used only by the loopback-free, intercepted WebView fixture in test.cjs.
// The simulated bridge carries a count and preferences. It never carries text.
const assert=require('node:assert/strict');
const card='[data-open="clipboard"]',toggle='[data-action="paste-toggle"]';
const power='[data-action="clipboard-toggle"]',back='[data-action="back"]';
const defaults={position:0,material:0,offsetX:0,offsetY:0,radius:15,fontSize:13,width:316,opacity:85,accent:0x6769ee};
const settled=page=>page.waitForSelector('.cb-inner[aria-busy="false"]');
const homePower=(page,checked)=>page.waitForSelector(toggle+'[aria-checked="'+checked+'"]:enabled');
const detailPower=(page,checked)=>page.waitForSelector(power+'[aria-checked="'+checked+'"]:enabled');

async function command(page,action,operation){
  const before=await page.evaluate(()=>calls.length);
  await operation();
  await page.waitForFunction(n=>calls.length>n&&acks===calls.length,before);
  const batch=await page.evaluate(n=>calls.slice(n),before);
  assert.equal(batch.length,1,'each change sends one request: '+JSON.stringify(batch));
  assert.equal(batch[0].action,action);
  assert.equal(batch[0].scope,'link');
  await settled(page);
  return batch[0];
}
async function number(page,key,value){
  const input=page.locator('#cb-'+key+'-number');
  return command(page,key==='pasteLimit'?'pasteLimit':'pasteAppearance',async()=>{
    await input.fill(String(value));await input.press('Enter');
  });
}
async function changePosition(page,index){
  const trigger=page.locator('#cb-position-select + .settings-choice__trigger');
  return command(page,'pasteAppearance',async()=>{
    // Wait for the outgoing menu's collapse animation before reusing its id.
    await page.locator('.settings-choice-popup').waitFor({state:'detached'});
    await trigger.scrollIntoViewIfNeeded();await trigger.click();
    const id=await trigger.getAttribute('aria-controls');
    const options=page.locator('#'+id+' [role="option"]');
    assert.equal(await options.count(),5);await options.nth(index).click();
  });
}
async function protocol(page){
  const checks=await page.evaluate(async()=>{
    const {validHostMessage,createBridge}=await import('./bridge.js');
    const failures=[],delivered=[];
    const b=createBridge({postMessage(m){delivered.push(m)}});
    const verify=(test,label)=>{if(!test)failures.push(label)};
    const valid=(state)=>validHostMessage({...mock,...state});
    const appearance=mock.pasteAppearance;
    verify(valid({pasteLimit:50,pasteCount:50}),'maximum valid history');
    verify(valid({pasteLimit:1,pasteCount:0}),'minimum valid history');
    for(const n of [0,51,-4,3.5,'10',false,null]){
      verify(!valid({pasteLimit:n,pasteCount:0}),'limit state '+n);
      verify(!b.localFeature('link','pasteLimit',{value:n}),'limit command '+n);
    }
    for(const n of [-1,51,3.5,'10',true,null,6])
      verify(!valid({pasteLimit:5,pasteCount:n}),'count '+n);
    for(const patch of [{position:5},{position:-1},{material:4},{material:-1},{offsetX:401},{offsetY:-401},{offsetY:.5},
      {radius:-1},{radius:29},{fontSize:10},{fontSize:19},{width:259},{width:481},{opacity:19},{opacity:101},
      {accent:'abcdef'},{accent:0x1000000},{accent:-1},{accent:1.5},{extra:true}]){
      const wrong={...appearance,...patch};
      verify(!valid({pasteAppearance:wrong}),'appearance state '+JSON.stringify(patch));
      verify(!b.localFeature('link','pasteAppearance',{value:wrong}),'appearance command '+JSON.stringify(patch));
    }
    for(const value of [{offsetX:2},null,[],{...appearance,fontSize:null}]){
      verify(!valid({pasteAppearance:value}),'malformed appearance state');
      verify(!b.localFeature('link','pasteAppearance',{value}),'malformed appearance command');
    }
    verify(!b.localFeature('link','pasteAppearance',{value:appearance,force:true}),'extra action data');
    verify(!b.localFeature('link','clearPasteHistory',{value:true}),'clear with payload');
    verify(!b.localFeature('link','pasteLimit',{value:5,text:'fake'}),'string leakage');
    verify(!valid({clipboardText:'simulation only'})&&!valid({pasteEntries:['fake']}),'raw clipboard text rejected');
    const changed={version:1,type:'clipboard-count',count:3};
    verify(validHostMessage(changed),'count update');
    for(const n of [-1,51,1.25,'5',null])verify(!validHostMessage({...changed,count:n}),'invalid count '+n);
    verify(!validHostMessage({...changed,text:'fake'}),'count update must never include text');
    verify(!delivered.length,'malformed request delivered');
    return failures;
  });
  assert.deepEqual(checks,[]);
}
async function desktop({page,shot,requests,checked}){
  await homePower(page,false);
  const cards=await page.locator('.CardGrid [data-open]').evaluateAll(nodes=>nodes.map(node=>node.dataset.open));
  assert.deepEqual(cards.slice(9),['link','clipboard']);
  assert.equal(await page.locator(card+' .Title').textContent(),'剪贴板');
  assert(!requests.some(f=>f.endsWith('/clipboard.js')||f.endsWith('/clipboard.css')),'clipboard assets stay lazy');
  assert.equal(await page.locator(toggle).count(),1);
  // WindSend starts disabled. Changing only the local picker must not enable it.
  await page.click(toggle);await homePower(page,true);await checked(false);
  assert.deepEqual(await page.evaluate(()=>calls.at(-1)),{scope:'link',version:1,action:'pasteHistory',value:true});
  await shot('clipboard-home');
  await page.fill('.SearchInput','剪贴板');await page.press('.SearchInput','Enter');
  await homePower(page,true);assert.equal(await page.locator(card).count(),1);
  await page.click(card);await settled(page);await detailPower(page,true);
  assert.equal(await page.evaluate(()=>mock.enabled),false);
  assert(!requests.some(f=>f.endsWith('/link.js')||f.endsWith('/link.css')),'no lazy-load of Link when opening Clipboard');
  assert.equal(await page.locator('.ln-service').count(),0);
  assert.equal(await page.inputValue('#cb-pasteLimit-number'),'5');
  await number(page,'width',332);
  assert.equal(await page.evaluate(()=>mock.pasteAppearance.width),332);
  await command(page,'pasteAppearance',()=>page.click('[data-cb="reset"]'));
  await command(page,'pasteHistory',()=>page.click(power));await detailPower(page,false);
  await page.click(back);await homePower(page,false);
  assert.equal(await page.inputValue('.SearchInput'),'剪贴板');
  await page.click(back);await homePower(page,false);await checked(false);
  assert.equal(await page.locator('[data-open]').count(),11);
  assert.equal(await page.evaluate(()=>calls.some(m=>m.action==='enable'||m.action==='disable')),false);
}
async function details({page,shot,checked}){
  await checked(true);await homePower(page,false);
  await page.click(card);await settled(page);await detailPower(page,false);
  await protocol(page);
  const preview=page.locator('.cb-preview'),selected=preview.locator('.cb-item[aria-selected="true"]');
  const input=key=>page.locator('#cb-'+key+'-number');
  const count=()=>preview.locator('.cb-item').count();
  const current=async()=>{assert.equal(await selected.count(),1);return selected.innerText()};
  assert.equal(await count(),5);
  const body=await page.locator('.ld-clipboard').innerText();
  assert.match(body,/Ctrl\s*\+\s*V/);assert.match(body,/滚轮/);assert.match(body,/锁屏/);assert.match(body,/内存/);
  assert.equal(await page.locator('[data-action="link-toggle"]').count(),0);
  // The appearance editor remains accessible with the listener turned off.
  await page.evaluate(()=>window.fail='pasteUnavailable');
  await command(page,'pasteHistory',()=>page.click(power));await detailPower(page,false);
  assert.equal(await page.evaluate(()=>mock.enabled),true);
  assert(await page.locator('.cb-alert').isVisible());
  await command(page,'pasteHistory',()=>page.click(power));await detailPower(page,true);
  assert.equal(await page.evaluate(()=>mock.enabled),true);
  const before=await page.evaluate(()=>calls.length);
  const editing=input('radius');
  await editing.fill('24');
  await page.evaluate(()=>{mock.pasteCount=3;hostPost({version:1,type:'clipboard-count',count:3})});
  assert.match(await page.locator('.cb-count').innerText(),/3/);
  assert.equal(await editing.inputValue(),'24');
  assert(await editing.evaluate(el=>el.ownerDocument.activeElement===el),'count does not take focus');
  await editing.press('Escape');
  assert.equal(await editing.inputValue(),String(defaults.radius));
  await preview.focus();
  const initial=await current();
  await preview.press('v');const next=await current();assert.notEqual(initial,next);
  const wheel=async delta=>preview.evaluate((el,n)=>el.dispatchEvent(new WheelEvent('wheel',{deltaY:n,bubbles:true,cancelable:true})),delta);
  await wheel(-120);assert.equal(await current(),initial);
  await wheel(120);assert.equal(await current(),next);
  assert.equal(await page.evaluate(()=>calls.length),before,'preview does not change host state');
  await preview.evaluate(el=>el.blur());
  await page.setViewportSize({width:1320,height:852});
  await page.evaluate(()=>document.querySelector('.cb-scroll').scrollTop=0);
  await shot('clipboard');
  await command(page,'pasteAppearance',()=>page.click('[data-cb-material="1"]'));
  await shot('clipboard-glass');
  await command(page,'pasteAppearance',()=>page.click('[data-cb-material="0"]'));
  await page.setViewportSize({width:1320,height:820});
  const topLimit=await number(page,'pasteLimit',50);assert.equal(topLimit.value,50);
  assert.equal(await count(),5);assert.equal(await input('pasteLimit').inputValue(),'50');
  assert.equal(await selected.getAttribute('aria-setsize'),'50');
  assert(!await page.locator('.cb-rail').evaluate(el=>el.hidden));
  await page.evaluate(()=>{mock.pasteCount=36;hostPost(mock)});await settled(page);
  await preview.focus();
  for(let i=0;i<7;++i)await preview.press('v');
  assert.equal(await count(),5);assert.notEqual(await current(),initial);
  assert.equal(await selected.getAttribute('aria-posinset'),'10');
  assert.equal(await preview.getAttribute('aria-activedescendant'),await selected.getAttribute('id'));
  await page.locator('.cb-item').first().click();
  assert.equal(await selected.getAttribute('aria-posinset'),'8');
  await number(page,'pasteLimit',1);assert.equal(await count(),1);
  assert.equal(await page.evaluate(()=>mock.pasteCount),1);
  await number(page,'pasteLimit',16);assert.equal(await count(),5);
  await input('pasteLimit').fill('51');await input('pasteLimit').press('Enter');
  assert.equal(await input('pasteLimit').inputValue(),'16');
  await input('pasteLimit').fill('38');await input('pasteLimit').press('Escape');
  assert.equal(await input('pasteLimit').inputValue(),'16');
  await page.evaluate(()=>window.fail='pasteSettings');
  await number(page,'pasteLimit',21);assert.equal(await input('pasteLimit').inputValue(),'16');
  for(const index of [1,2,3,4,0]){
    const change=await changePosition(page,index);
    assert.equal(change.value.position,index);
  }
  for(const index of [1,2,3,0,1]){
    const change=await command(page,'pasteAppearance',()=>page.click('[data-cb-material="'+index+'"]'));
    assert.equal(change.value.material,index);
  }
  for(const [key,value] of [['offsetX',-287],['offsetY',-30],['width',460],['radius',26],['opacity',78],['fontSize',17]]){
    const change=await number(page,key,value);
    assert.equal(change.value[key],value);assert.equal(await input(key).inputValue(),String(value));
  }
  await command(page,'pasteAppearance',()=>page.locator('#cb-offsetY').press('ArrowRight'));
  assert.equal(await input('offsetY').inputValue(),'-29');
  await input('offsetX').fill('401');await input('offsetX').press('Enter');
  assert.equal(await input('offsetX').inputValue(),'-287');
  const picker=page.locator('#cb-accent');
  const preset=page.locator('[data-cb-accent]').nth(2);
  const picked=await command(page,'pasteAppearance',()=>preset.click());
  assert.equal(picked.value.accent,Number(await preset.getAttribute('data-cb-accent')));
  assert.equal(await preset.getAttribute('aria-pressed'),'true');
  await command(page,'pasteAppearance',()=>picker.evaluate(el=>{
    el.value='#12bdab';el.dispatchEvent(new Event('input',{bubbles:true}));el.dispatchEvent(new Event('change',{bubbles:true}));
  }));
  const wanted={position:0,material:1,offsetX:-287,offsetY:-29,width:460,radius:26,opacity:78,fontSize:17,accent:0x12bdab};
  assert.deepEqual(await page.evaluate(()=>mock.pasteAppearance),wanted);
  assert.equal(await picker.inputValue(),'#12bdab');
  assert.equal(await page.locator('.cb-popup').evaluate(el=>el.style.getPropertyValue('--cb-highlight')),'#12bdab');
  await changePosition(page,4);
  await page.locator('[data-cb="reset"]').scrollIntoViewIfNeeded();
  await shot('paste-appearance');
  await page.evaluate(()=>window.fail='pasteSettings');
  await command(page,'pasteAppearance',()=>page.click('[data-cb-material="2"]'));
  assert.equal(await page.evaluate(()=>mock.pasteAppearance.material),1);
  assert.equal(await page.getAttribute('[data-cb-material="1"]','aria-pressed'),'true');
  assert(await page.locator('.cb-alert').isVisible());
  await page.click(back);await checked(true);await homePower(page,true);
  await page.click(card);await settled(page);
  assert.equal(await input('pasteLimit').inputValue(),'16');
  assert.equal(await input('radius').inputValue(),'26');assert.equal(await picker.inputValue(),'#12bdab');
  await command(page,'pasteAppearance',()=>page.click('[data-cb="reset"]'));
  assert.deepEqual(await page.evaluate(()=>mock.pasteAppearance),defaults);
  assert.equal(await input('pasteLimit').inputValue(),'16');await detailPower(page,true);
  await page.evaluate(()=>{mock.pasteCount=4;hostPost(mock)});await settled(page);
  const clear='[data-cb="clear"]',confirm='[data-cb="confirm-clear"]';
  await page.click(clear);await page.waitForSelector(confirm);
  await page.click('[data-cb="cancel-clear"]');
  assert(!await page.evaluate(()=>calls.some(m=>m.action==='clearPasteHistory')));
  await page.click(clear);
  const cleared=await command(page,'clearPasteHistory',()=>page.click(confirm));
  assert.deepEqual(cleared,{scope:'link',version:1,action:'clearPasteHistory'});
  assert.equal(await page.evaluate(()=>mock.pasteCount),0);
  assert(await page.locator(clear).isDisabled());
  await number(page,'pasteLimit',5);await page.click(back);
  await homePower(page,true);await checked(true);
  await page.click(toggle);await homePower(page,false);await checked(true);
}
async function layout({page,shot,theme,lang,width}){
  await page.click(card);await settled(page);
  assert.equal(await page.locator('.cb-item').count(),5);
  const description=await page.locator('.ld-clipboard').innerText();
  assert(!description.includes('undefined')&&!description.includes('[object Object]'));
  await page.evaluate(()=>{Object.assign(mock,{pasteLimit:50,pasteCount:0,pasteAppearance:{...mock.pasteAppearance,
    position:4,material:2,offsetX:-400,offsetY:400,width:480,radius:28,fontSize:18,opacity:20}});hostPost(mock)});
  await settled(page);
  await shot('paste-'+lang+width);
  const overflow=await page.evaluate(()=>Array.from(document.querySelectorAll('.ld-clipboard,.cb-inner,.cb-card,.cb-preview,.cb-scroll,.cb-item,.cb-picker,.ld-clipboard .setting-range,.ld-clipboard .setting-range-controls')).filter(el=>el.clientWidth&&el.scrollWidth>el.clientWidth+2).map(el=>el.className));
  assert.deepEqual(overflow,[],lang+' '+theme+' '+width);
  assert.equal(await page.inputValue('#cb-pasteLimit-number'),'50');
  assert.equal(await page.inputValue('#cb-width-number'),'480');
  await page.waitForTimeout(150);
  const fit=await page.evaluate(()=>{
    const preview=document.querySelector('.cb-preview').getBoundingClientRect();
    const panel=document.querySelector('.cb-popup').getBoundingClientRect();
    return panel.left>=preview.left-1&&panel.right<=preview.right+1&&panel.top>=preview.top-1&&panel.bottom<=preview.bottom+1;
  });
  assert(fit,'full-size preview clipped at '+width);
  await page.click(back);
  await page.waitForSelector(card);
  assert.equal(await page.inputValue('.SearchInput'),'clipboard');
}
module.exports={desktop,details,layout};
