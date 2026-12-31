import test from 'node:test';
import assert from 'node:assert/strict';
import {createBridge,validHostMessage} from '../bridge.js';
import {initialState,reduce} from '../state.js';
import {catalog,search,syncPetCard} from '../pages.js';
import {setLanguage} from '../localization.js';

const snapshot=(fields={})=>({version:1,type:'bongoCat-state',enabled:false,running:false,error:'',...fields});
const state=(fields={},status='ready')=>({...initialState(),bongoCat:snapshot(fields),bongoCatStatus:status});

test('BongoCat accepts only its own actions and typed native replies',()=>{
  const posted=[];
  const bridge=createBridge({postMessage:data=>posted.push(data)});
  for(const action of ['snapshot','enable','disable']){
    assert.ok(bridge.localFeature('bongoCat',action));
    assert.deepEqual(posted.at(-1),{version:1,scope:'bongoCat',action});
  }
  assert.equal(bridge.localFeature('bongoCat','open'),false);
  assert.equal(bridge.localFeature('bongoCat','enable',{path:'other.exe'}),false);
  assert.equal(posted.length,3);
  for(const error of ['','missing','runtime','save'])assert.ok(validHostMessage(snapshot({error})));
  for(const fields of [{error:'other'},{enabled:1},{running:'true'},{version:2},{extra:true}])
    assert.equal(validHostMessage(snapshot(fields)),false);
});

test('the independent home switch waits for the host and stays accessible in search',()=>{
  const home=catalog(initialState(),false);
  assert.match(home,/aria-checked="false" aria-label="BongoCat 桌宠"[^>]*data-action="bongoCat-toggle" disabled/);
  assert.doesNotMatch(catalog(initialState(),true),/bongoCat-toggle/);
  assert.match(search({...state(),query:'桌宠'}),/在桌面显示互动小猫/);
  assert.match(catalog(state({enabled:true,running:true}),false),/aria-checked="true" aria-label="BongoCat 桌宠"/);
  assert.match(catalog(state({error:'missing'}),false),/未找到 BongoCat[^<]*[\s\S]*bongoCat-toggle" disabled/);
  assert.match(catalog(state({error:'runtime'}),false),/桌宠运行异常/);
  assert.match(catalog(state({error:'save'}),false),/桌宠设置未保存/);
  assert.match(catalog(reduce(initialState(),{type:'unavailable',scope:'all'}),false),/桌宠服务未响应/);
  setLanguage('en');
  try{assert.match(search({...state(),query:'bongocat'}),/BongoCat desktop pet/);}
  finally{setLanguage('zh-CN');}
});

test('switch and inline message refresh together without replacing the card',()=>{
  const hint={};
  const button={classList:{toggle(){}},setAttribute(name,value){this[name]=value;}};
  const root={
    querySelectorAll:key=>key==='[data-action="bongoCat-toggle"]'?[button]:[],
    querySelector:key=>key==='#bongoCat-status'?hint:null,
  };
  syncPetCard(root,state({},'saving'));
  assert.equal(button.disabled,true);
  assert.equal(button['aria-checked'],'false');
  syncPetCard(root,state({enabled:true,running:true}));
  assert.equal(button.disabled,false);
  assert.equal(button['aria-checked'],'true');
  syncPetCard(root,state({enabled:true,error:'missing'},'error'));
  assert.match(hint.textContent,/未找到 BongoCat/);
  assert.equal(button.disabled,false,'a missing program does not prevent disabling a saved preference');
});
