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
  const controls={prev,play,next,like};
  const mask=Object.values(controls).reduce((n,b,i)=>n+(b?1<<i:0),0);
  return {state:{title,artist,playing,liked,mask,key:title+'|'+artist},controls};
}
function connect(){
  const port=chrome.runtime.connect({name:'player'});
  port.onMessage.addListener(({action,key})=>{
    const {state,controls}=player();
    if(action==='status')port.postMessage(state);
    else if(state.key===key && ['prev','play','next','like'].includes(action)){
      controls?.[action]?.click();
      port.postMessage(player().state);
    }
  });
  port.onDisconnect.addListener(()=>{if(chrome.runtime.id)setTimeout(connect,2000);});
}
connect();
