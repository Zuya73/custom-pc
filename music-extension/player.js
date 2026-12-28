let lastImage, cachedCover;
function sampleCover(root){
  const img=root.querySelector('img[class*="Cover"],[class*="Cover"] img,.track__cover img');
  if(!img?.complete || !img.naturalWidth)return {};
  const src=img.currentSrc||img.src;
  if(src===lastImage)return cachedCover;
  lastImage=src;
  cachedCover={};
  try{
    // Sample only the pixels Chrome permits this page to read.
    const canvas=document.createElement("canvas");
    canvas.width=canvas.height=14;
    const ctx=canvas.getContext("2d");
    ctx.drawImage(img,0,0,14,14);
    const data=ctx.getImageData(0,0,14,14).data;
    let art="",sum=[0,0,0],weights=0;
    for(let i=0;i<data.length;i+=4){
      const rgb=data.slice(i,i+3);
      const weight=1+Math.max(...rgb)-Math.min(...rgb);
      weights+=weight;
      for(let j=0;j<3;j++){
        art+=rgb[j].toString(16).padStart(2,"0");
        sum[j]+=weight*rgb[j];
      }
    }
    cachedCover={art,accent:sum.map(v=>Math.round(v/weights))};
  }catch{/* Cross-origin image. Keep the default palette. */}
  return cachedCover;
}
function player(){
  const root=document.querySelector('[class*="PlayerBarDesktop_root"],[class*="PlayerBar_root"],[data-test-id="PLAYERBAR"],.player-controls,.player-controls__wrapper') ||
    [...document.querySelectorAll('footer,[class*="PlayerBarDesktop"],[class*="PlayerBar_"]')].find(e=>e.querySelectorAll('button').length>=3);
  if(!root)return {state:{title:'',artist:'',key:'',playing:false,liked:false,mask:0}};
  const buttons=[...root.querySelectorAll('button,[role="button"],.player-controls__btn,.d-like')].filter(e=>!e.disabled&&e.getAttribute('aria-disabled')!=='true'&&e.getClientRects().length);
  const name=b=>[b.getAttribute('aria-label'),b.title,b.getAttribute('data-test-id'),b.className,b.querySelector('use')?.getAttribute('href')].filter(Boolean).join(' ').toLowerCase();
  const find=re=>buttons.find(b=>re.test(name(b)));
  const prev=find(/предыдущ|previous|prevbutton|__prev|_prev\b/);
  const next=find(/следующ|nextbutton|__next|_next\b|\bnext\b/);
  const play=find(/пауз|воспроизв|продолжить|играть|playbutton|pausebutton|__play|\b(play|pause)\b|_play\b|_pause\b/);
  const like=buttons.find(b=>!/(?:^|\s)не нравится|dislike|не рекоменд|добавить в плейлист/.test(name(b)) && /нравится|понравивш|любим|лайк|likebutton|_like\b|d-like|\blike\b|unlike|коллекц/.test(name(b)));
  const meta=navigator.mediaSession?.metadata;
  const title=(root.querySelector('a[href*="/track/"],[class*="Meta_title"],.track__title')?.textContent?.trim()||meta?.title||'').slice(0,160);
  const artist=([...root.querySelectorAll('a[href*="/artist/"]')].map(e=>e.textContent.trim()).filter(Boolean).join(', ')||meta?.artist||'').slice(0,160);
  const playing=play?/пауз|pause/.test(name(play))||navigator.mediaSession?.playbackState==='playing':false;
  const pressed=like?.getAttribute('aria-pressed');
  const liked=!!like && (pressed==='true' || (pressed!=='false' &&
    /убрать|удалить|снять|unlike|liked|_active|_on\b|filled|в избранном/.test(name(like))));
  const shuffle=find(/перемеша|случайном порядке|shuffle/);
  const repeat=find(/повтор|repeat/);
  const active=b=>!!b&&(b.getAttribute("aria-pressed")==="true"||/выключить|отключить|_active|_on\b/.test(name(b)));
  const slider=root.querySelector('input[type="range"][aria-label*="таймкод" i],input[type="range"][aria-label*="перемот" i],input[type="range"][aria-label*="прогресс" i],[class*="Progress"] input[type="range"],[class*="Seek"] input[type="range"]');
  const seek=slider && !slider.disabled && Number(slider.max)>Number(slider.min||0)?slider:null;
  const progress=seek?Math.round(1000*(Number(seek.value)-Number(seek.min||0))/(Number(seek.max)-Number(seek.min||0))):null;
  const controls={prev,play,next,like,shuffle,repeat,seek};
  const mask=Object.values(controls).reduce((n,b,i)=>n+(b?1<<i:0),0);
  return {state:{...sampleCover(root),title,artist,playing,liked,mask,progress,shuffle:active(shuffle),repeat:active(repeat),key:title+'|'+artist},controls};
}
function connect(){
  const port=chrome.runtime.connect({name:'player'});
  port.onMessage.addListener(({action,key,fraction})=>{
    const {state,controls}=player();
    if(action==='status')port.postMessage(state);
    else if(state.key===key && ['prev','play','next','like','shuffle','repeat'].includes(action)){
      controls?.[action]?.click();
      port.postMessage(player().state);
    }else if(state.key===key && action==="seek" && controls?.seek && Number.isInteger(fraction) && fraction>=0 && fraction<=1000){
      const el=controls.seek;
      const min=Number(el.min||0);
      const set=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set;
      set.call(el,String(min+(Number(el.max)-min)*fraction/1000));
      el.dispatchEvent(new Event("input",{bubbles:true}));
      el.dispatchEvent(new Event("change",{bubbles:true}));
      port.postMessage(player().state);
    }
  });
  port.onDisconnect.addListener(()=>{if(chrome.runtime.id)setTimeout(connect,2000);});
}
connect();
