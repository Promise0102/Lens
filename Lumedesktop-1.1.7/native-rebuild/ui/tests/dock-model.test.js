import test from 'node:test';
import assert from 'node:assert/strict';
import {createBridge} from '../bridge.js';
import {initialState,reduce} from '../state.js';
import {validDockState,dockPage,dockNotice,dockSummary} from '../dock.js';

const snapshot=(changes={})=>({version:1,type:'dock-state',enabled:true,running:true,
  material:'liquid-glass',reflection:false,systemTray:false,iconScale:100,position:50,bottomOffset:0,
  iconSpacing:10,pinned:0,added:0,materialStatus:'native-ready',loadStatus:'loaded',error:'',
  result:'snapshot',saved:false,...changes});
const receive=(state,message)=>reduce(state,{type:'host',message});

test('partial Dock updates use the original defaults and await native confirmation',()=>{
  const initial=initialState();
  const current=receive(initial,snapshot());
  assert.deepEqual(current.dock,{...initial.dock,enabled:true,running:true});
  const pending=reduce(current,{type:'request',scope:'dock',key:'iconScale',value:89});
  assert.equal(receive(pending,snapshot()).dockStatus,'saving');
  assert.equal(receive(pending,snapshot({error:'save'})).dockStatus,'error');
  const saved=receive(pending,snapshot({result:'applied',saved:true,iconScale:89}));
  assert.equal(saved.dock.iconScale,89);
  assert.equal(saved.dockStatus,'saved');
  assert.ok(dockNotice(saved,{previousStatus:'saving'}));
  assert.equal(dockNotice(saved,{previousStatus:'saved'}),null);
});

test('input-only commands and snapshot-only keys cannot cross directions',()=>{
  const send=createBridge({postMessage:()=>{}}).send;
  for(const [key,value] of [['summonShortcut',2093],['summonCapture',true]]){
    assert.equal(send('dock',key,value),true);
    assert.equal(validDockState(snapshot({[key]:value})),false);
  }
  for(const [key,value] of [['running',false],['pinned',10],['summonShortcutCode',2093]]){
    assert.equal(validDockState(snapshot({[key]:value})),true);
    assert.equal(send('dock',key,value),false);
  }
  for(const key of ['__proto__','constructor','hasOwnProperty','unexpected']){
    assert.equal(validDockState(snapshot({[key]:true})),false);
    assert.equal(send('dock',key,true),false);
  }
  assert.equal(validDockState(snapshot({saved:true})),false);
  assert.equal(validDockState(snapshot({screen:undefined})),true);
  assert.equal(validDockState(snapshot({animation:undefined})),false);
});

test('the same control dependencies apply on both axes and while saving',()=>{
  for(const edge of ['top','bottom','left','right'])for(const enabled of [true,false]){
    const base=receive(initialState(),snapshot({edge,positionMode:'left',reflection:enabled,animation:enabled,launchpadEnabled:enabled}));
    assert.ok(dockSummary(base.dock));
    for(const dockStatus of ['idle','saving']){
      const state={...base,dockStatus};
      const html=dockPage(state,'dock')+dockPage(state,'settings');
      const ranges=[...html.matchAll(/<input id="dock-[^"]+" type="range"[^>]*data-numeric-key="([^"]+)"[^>]*>/g)];
      assert.equal(ranges.length,9);
      for(const [tag,key] of ranges){
        const gated=/^(reflection|animation|launchpad)/.test(key);
        assert.equal(tag.includes('disabled'),dockStatus==='saving'||gated&&!enabled,key);
      }
    }
  }
});
