const vm=require('node:vm'), fs=require('node:fs'),assert=require('node:assert/strict');
let onMessage, last, clicked=[];
const names=['Предыдущий трек','Пауза','Следующий трек','Мне нравится'];
const buttons=names.map((title,i)=>({title,getAttribute(){return null},querySelector(){},getClientRects(){return [1]},click(){clicked.push(i);if(i===3)this.title='Убрать из понравившихся';if(i===1)this.title='Воспроизвести'}}));
const root={querySelectorAll:s=>s.includes('button')?buttons:[],querySelector(){}};
const port={onMessage:{addListener:f=>onMessage=f},onDisconnect:{addListener(){}},postMessage:v=>last=v};
vm.runInNewContext(fs.readFileSync('music-extension/player.js','utf8'),{chrome:{runtime:{connect:()=>port}},document:{querySelector:()=>root},navigator:{mediaSession:{metadata:{title:'test',artist:'artist'}}}});
onMessage({action:'status'});assert.equal(last.mask,15);assert(last.playing);
for(const action of ['prev','play','next','like'])onMessage({action,key:last.key});
onMessage({action:'like',key:'wrong'});
assert.deepEqual(clicked,[0,1,2,3]);onMessage({action:'status'});assert(!last.playing);assert(last.liked);
buttons[3].title='Убрать из коллекции';onMessage({action:'like',key:last.key});assert.equal(clicked.length,5);

buttons[3].title='Не нравится';
onMessage({action:'status'});assert.equal(last.mask,7);
buttons[3].title='Убрать из коллекции';
buttons[3].getAttribute=k=>k==='aria-pressed'?'false':null;
buttons[2].disabled=true;
onMessage({action:'status'});assert.equal(last.mask,11);assert.equal(last.liked,false);
onMessage({action:'next',key:last.key});assert.equal(clicked.length,5);

// Simulate Chrome native messaging without touching the actual browser.
function fakePort() {
  const sink = () => ({addListener(f){this.fire=f;}});
  return {
    onDisconnect:sink(),onMessage:sink(),messages:[],
    name:'player',sender:{frameId:0,origin:'https://music.yandex.ru'},
    postMessage(m){this.messages.push(m);},
    disconnect(){this.closed=true;}
  };
}
const native = fakePort(), a = fakePort(), b = fakePort();
let connect, now=5000;
vm.runInNewContext(fs.readFileSync('music-extension/worker.js','utf8'),{
  chrome:{runtime:{connectNative:()=>native,onConnect:{addListener:f=>connect=f}}},
  Date:{now:()=>now},setInterval(){},clearInterval(){},setTimeout(){}
});
const foreign=fakePort();
foreign.sender.origin='https://invalid.example';
connect(foreign);assert.equal(foreign.messages.length,0);
connect(a);connect(b);
a.onMessage.fire({key:'A',mask:15,title:'A',playing:false});
b.onMessage.fire({key:'B',mask:15,title:'B',playing:true});
assert.equal(native.messages.at(-1).key,'B');
b.onMessage.fire({key:'B',mask:7,title:'B',playing:false});
assert.equal(native.messages.at(-1).key,'B');
native.onMessage.fire({key:'A',action:'like'});
native.onMessage.fire({key:'B',action:'like'});
assert.equal(b.messages.length,1);
native.onMessage.fire({key:'B',action:'play'});
assert.equal(b.messages.at(-1).action,'play');
now+=4000;
native.onMessage.fire({key:'B',action:'next'});
assert.equal(b.messages.length,2);
a.onMessage.fire({key:'A',mask:15,title:'A',playing:true});
assert.equal(native.messages.at(-1).key,'A');
const picture="ff88cc".repeat(88*88);
a.onMessage.fire({key:"A",mask:127,title:"A",playing:true,cover:picture});
assert.equal(native.messages.at(-1).cover,undefined);
native.onMessage.fire({coverSize:88});
assert.equal(native.messages.at(-1).cover,picture);
a.onMessage.fire({key:"A",mask:127,title:"A",playing:true,progress:400});
assert.equal(native.messages.at(-1).cover,undefined);
for(const action of ["repeat","shuffle"]) {
  native.onMessage.fire({key:"A",action});
  assert.equal(a.messages.at(-1).action,action);
}
a.onMessage.fire({key:"A",mask:127,title:"A",playing:true,cover:null});
assert.equal(native.messages.at(-1).cover,null);
a.onDisconnect.fire();b.onDisconnect.fire();
assert(native.closed);

// Exercise optional controls and seek without modifying a real account.
class Range{
 constructor(){this.min='0';this.max='180';this.value='45';this.events=[];}
 set value(v){this.position=Number(v)}
 get value(){return this.position}
 dispatchEvent(e){this.events.push(e.type);}
}
const range=new Range();
buttons.push(...['Перемешать','Повтор трека'].map(title=>({
  title,getAttribute(){return null},querySelector(){},getClientRects(){return [1]},click(){clicked.push(title)}
})));
root.querySelector=s=>s.includes('range')?range:s.includes('Cover')?{complete:true,naturalWidth:14,src:'local'}:null;
const metaWithCover={title:'test',artist:'artist'};
const pixels=new Uint8ClampedArray(14*14*4).fill(100);
const full=new Uint8ClampedArray(88*88*4).fill(100);
vm.runInNewContext(fs.readFileSync('music-extension/player.js','utf8'),{
  chrome:{runtime:{connect:()=>port}},document:{querySelector:()=>root,createElement:()=>({
    getContext:()=>({drawImage(){},getImageData(x,y,w){return {data:w===88?full:pixels}}})
  })},navigator:{mediaSession:{metadata:metaWithCover}},
  Event:class{constructor(type){this.type=type}},HTMLInputElement:Range
});
onMessage({action:'status'});
assert.equal(last.progress,250);
assert.equal(last.mask,123);
assert.equal(last.art.length,1176);
assert.equal(last.cover.length,88*88*6);
onMessage({action:"status"});
assert.equal(last.cover,undefined);
assert.equal(last.accent.join(','),'100,100,100');
for(const action of ['shuffle','repeat'])onMessage({action,key:last.key});
assert.deepEqual(clicked.slice(-2),['Перемешать','Повтор трека']);
onMessage({action:'seek',key:'other',fraction:750});
onMessage({action:'seek',key:last.key,fraction:1100});
assert.equal(range.value,45);
onMessage({action:'seek',key:last.key,fraction:750});
assert.equal(range.value,135);
assert.deepEqual(range.events,['input','change']);
assert.equal(last.progress,750);

root.querySelector=s=>s.includes('/track/')?{textContent:'a'.repeat(159)+'😀'}:null;
onMessage({action:'status'});
assert.equal(last.title,'a'.repeat(159));

metaWithCover.artwork=[{src:'late'}];
const lateImage={complete:false,naturalWidth:14,src:'late'};
root.querySelector=s=>s.includes('Cover')?lateImage:null;
onMessage({action:'status'});
assert.equal(last.art,undefined);
lateImage.complete=true;
onMessage({action:'status'});
assert.equal(last.cover.length,88*88*6);

// A failed host startup, failed write and stale disconnect must all recover.
let attach, poll, again, tries=0;
const broken=fakePort(), recovered=fakePort(), deadTab=fakePort(), goodTab=fakePort();
broken.postMessage=()=>{throw Error('host exited')};
vm.runInNewContext(fs.readFileSync('music-extension/worker.js','utf8'),{
  chrome:{runtime:{connectNative(){
    if(++tries===1)throw Error('busy');
    return tries===2?broken:recovered;
  },onConnect:{addListener:f=>attach=f}}},
  setInterval(f){poll=f},clearInterval(){},
  setTimeout(f){again=f;return 1},clearTimeout(){}
});
attach(deadTab);attach(goodTab);
assert.equal(tries,1);
again();
const state={key:'live',mask:15,title:'live',playing:true};
goodTab.onMessage.fire(state);
again();
broken.onDisconnect.fire();
deadTab.postMessage=()=>{throw Error('closed')};
poll();
goodTab.onMessage.fire(state);
assert.equal(recovered.messages.at(-1).key,'live');
recovered.onMessage.fire({action:'play',key:'live'});
assert.equal(goodTab.messages.at(-1).action,'play');
goodTab.onDisconnect.fire();
assert(recovered.closed);
