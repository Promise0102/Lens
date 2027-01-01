import test from 'node:test';
import assert from 'node:assert/strict';
import {createBridge,managerNavigation,validHostMessage} from '../bridge.js';
import {initialState,reduce} from '../state.js';

function host(hash) {
  const commands=[];
  const bridge=createBridge({postMessage:value=>commands.push(value)});
  const location=new URL('https://lume.local/index.html'+hash);
  const view={location,history:{replaceState:(_,__,path)=>{location.href=new URL(path,location).href;}}};
  return {commands,location,load:()=>managerNavigation(view,bridge)};
}

test('a native editor returns home only when navigation reaches the desktop catalog',()=>{
  const {commands,load}=host('#lens-details');
  const manager=load();
  let state=initialState();
  for(const event of [{type:'navigate',view:'widgets'},{type:'navigate',view:'clock'},{type:'back'},{type:'back'}]) {
    const next=reduce(state,event);
    assert.deepEqual(commands,[]);
    manager.changed(state.view,next.view,event.type);
    state=next;
  }
  assert.deepEqual(commands,['v1|manager-home']);
  for(const page of ['widgets','systemGlass','link','clipboard']) {
    assert.equal(validHostMessage({version:1,type:'navigate',page}),true);
    assert.equal(validHostMessage({version:1,type:'navigate',page,section:'unknown'}),false);
  }
});

test('restoring a minimized catalog consumes its scroll position and retains the native return route on reload',()=>{
  const {commands,location,load}=host('#resume-widgets-164-lens-details');
  const grid={scrollTop:0};
  const manager=load();
  assert.equal(manager.list,'widgets');
  manager.restore(grid);
  assert.equal(grid.scrollTop,164);
  assert.equal(location.hash,'#lens-details');
  const reload=load();
  assert.equal(reload.list,undefined);
  reload.changed('widgets','desktopBeauty','navigate');
  assert.deepEqual(commands,['v1|manager-home']);
});

test('ordinary web sessions and invalid bookmarks never signal the native host',()=>{
  for(const hash of ['','#resume-widgets-43','#resume-home-9999999-lens-details']) {
    const {commands,load}=host(hash);
    load().restore(null);
    load().changed('clock','desktopBeauty','back');
    assert.deepEqual(commands,[]);
  }
  managerNavigation({},{}).restore(null);
});

test('only a success flag is accepted for a command completed during a view change',()=>{
  const reply={version:1,type:'manager-change',saved:false};
  assert.equal(validHostMessage(reply),true);
  assert.equal(validHostMessage({...reply,message:'discard'}),false);
  assert.equal(validHostMessage({...reply,saved:'false'}),false);
});
