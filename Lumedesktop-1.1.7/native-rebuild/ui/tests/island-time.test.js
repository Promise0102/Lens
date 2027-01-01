import test from 'node:test';
import assert from 'node:assert/strict';
import {createBridge,validHostMessage} from '../bridge.js';
import {initialState,reduce} from '../state.js';
import {islandPage} from '../dynamic-island.js';
import {setLanguage} from '../localization.js';
import {createComponentSettingsCommands} from '../component-settings-commands.js';

const snapshot=(fields={})=>({version:1,type:'dynamicIsland-state',enabled:false,running:false,locked:false,
  expanded:false,focusing:false,finished:false,remaining:0,hideFullscreen:true,topmost:true,hover:false,autoHide:false,size:'standard',material:'none',
  loadStatus:'fresh',error:'',result:'snapshot',saved:false,...fields});
const receive=(state,fields)=>reduce(state,{type:'host',message:snapshot(fields)});

test('compact time follows lyrics and leaves the expanded clock on Home',()=>{
  assert.ok(validHostMessage({type:'navigate',version:1,page:'dynamicIsland',section:'time'}));
  const state=receive(initialState(),{compactFace:2,compactTimeFont:5});
  for(const language of ['zh-CN','en']){
    setLanguage(language);
    const html=islandPage(state,'time');
    assert.match(html,/data-tab="lyrics"[\s\S]*?<\/button>\s*<button[^>]+data-tab="time"/);
    assert.match(html,language==='en'?/Pixel/:/像素/);
    assert.match(html,/data-time-clock/);
    assert.match(html,language==='en'?/>None</:/>无</);
    for(const key of ['compactFace','compactTimeFont']){
      assert.equal(html.split(`data-island-time="${key}"`).length-1,7);
      assert.ok(html.includes(`data-island-time="${key}" data-value="${state.dynamicIsland[key]}"`));
    }
    assert.doesNotMatch(html,/data-island-clock-style/);
    assert.match(islandPage(state,'home'),/data-island-clock-style="simple"/);
  }
  setLanguage('zh-CN');
});
test('compact preview accepts either hidden component and both hidden',()=>{
  for(const compactFace of [2,6])for(const compactTimeFont of [5,6]){
    const state=receive(initialState(),{compactFace,compactTimeFont});
    const html=islandPage(state,'time');
    assert.equal(html.includes('<span data-time-face></span>'),compactFace===6);
    assert.equal(html.includes('<span data-time-clock></span>'),compactTimeFont===6);
    assert.equal(state.dynamicIsland.compactFace,compactFace);
    assert.equal(state.dynamicIsland.compactTimeFont,compactTimeFont);
  }
});
test('time switch accepts only a boolean, keeps the chosen styles and follows native confirmation',()=>{
  const sent=[],bridge=createBridge({postMessage:m=>sent.push(m)});
  const key='compactTimeEnabled',style={compactFace:3,compactTimeFont:5};
  let state=receive(initialState(),style);
  const controller=createComponentSettingsCommands({getState:()=>state,request:(...args)=>bridge.send(...args)});
  assert.equal(state.dynamicIsland[key],true);
  for(const enabled of [false,true]){
    assert.ok(controller.action('dynamicIsland-'+key));
    assert.equal(sent.pop(),'v1|dynamicIsland|compactTimeEnabled|'+enabled);
    state=reduce(state,{type:'request',scope:'dynamicIsland',key,value:enabled});
    assert.equal(state.dynamicIsland[key],!enabled);
    const fields={...style,[key]:enabled,result:'applied',saved:true,loadStatus:'loaded'};
    assert.ok(validHostMessage(snapshot(fields)));
    state=receive(state,fields);
    const html=islandPage(state,'time');
    assert.ok(html.includes(`role="switch" aria-checked="${enabled}"`));
    assert.ok(html.includes(`class="island-time-pill" data-enabled="${enabled}"`));
    assert.ok(html.includes('class="island-time-content" data-style="3/5"'));
    assert.equal(html.match(/aria-pressed="true"/g)?.length,2);
    assert.equal(state.dynamicIsland.compactFace,3);
    assert.equal(state.dynamicIsland.compactTimeFont,5);
  }
  for(const value of [0,1,'true','false',null]){
    assert.equal(validHostMessage(snapshot({[key]:value})),false);
    assert.equal(bridge.send('dynamicIsland',key,value),false);
  }
});
test('compact style messages allow the six native styles and None',()=>{
  const sent=[],bridge=createBridge({postMessage:m=>sent.push(m)});
  for(const key of ['compactFace','compactTimeFont']){
    for(let value=0;value<7;value++){
      assert.ok(validHostMessage(snapshot({[key]:value})));
      assert.ok(bridge.send('dynamicIsland',key,value));
      assert.equal(sent.pop(),`v1|dynamicIsland|${key}|${value}`);
    }
    for(const value of [-1,7,1.5,'2',false,null]){
      assert.equal(validHostMessage(snapshot({[key]:value})),false);
      assert.equal(bridge.send('dynamicIsland',key,value),false);
    }
  }
});
test('old snapshots default to zero and settings follow native confirmations and menu updates',()=>{
  let state=receive(initialState());
  assert.equal(state.dynamicIsland.compactFace,0);
  assert.equal(state.dynamicIsland.compactTimeFont,0);
  state=reduce(state,{type:'request',scope:'dynamicIsland',key:'compactFace',value:4});
  assert.equal(state.dynamicIsland.compactFace,0);
  state=receive(state,{compactFace:4,compactTimeFont:3,result:'applied',saved:true,loadStatus:'loaded'});
  assert.equal(state.dynamicIslandStatus,'saved');
  assert.equal(state.dynamicIsland.compactFace,4);
  state=receive(state,{compactFace:1,compactTimeFont:5,clockStyle:'flip'});
  assert.equal(state.dynamicIsland.compactFace,1);
  assert.equal(state.dynamicIsland.compactTimeFont,5);
  assert.equal(state.dynamicIsland.clockStyle,'flip');
});

test('the compact time panel keeps both selections while disabled or waiting for a save',()=>{
  for(const compactTimeEnabled of [false,true])for(const status of ['idle','loading','saving','unavailable']){
    const state=receive(initialState(),{compactTimeEnabled,compactFace:6,compactTimeFont:4});
    state.dynamicIslandStatus=status;
    const page=islandPage(state,'time');
    const buttons=[...page.matchAll(/<button [^>]+data-island-time="[^"]+"[^>]*>/g)].map(m=>m[0]);
    assert.equal(buttons.length,14);
    assert.equal(buttons.filter(b=>b.includes('disabled')).length,!compactTimeEnabled||status!=='idle'?14:0);
    assert.equal(buttons.filter(b=>b.includes('aria-pressed="true"')).length,2);
    assert.match(page,/<span data-time-face><\/span>/);
    assert.match(page,/<span data-time-clock><svg/);
    assert.match(page,/class="island-time-content" data-style="6\/4"/);
  }
});
