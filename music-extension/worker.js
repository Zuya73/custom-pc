const tabs = new Map();
const actions = ['prev', 'play', 'next', 'like','shuffle','repeat','seek'];
let native = null, timer, selected, last = '', sent = 0;
let supportsCover=false, lastCover;

function stop() {
  clearInterval(timer);
  const old = native;
  native = selected = null;
  last = '';
  supportsCover=false;
  lastCover=undefined;
  old?.disconnect();
}

function publish() {
  if (!native) return;
  const now = Date.now();
  // Keep the paused tab selected while another idle music tab is open.
  const rank = ([p, v]) => 8 * Number(v.state.playing) +
    4 * Number(!!v.state.mask) + 2 * Number(!!v.state.title) + Number(p === selected);
  const [best] = [...tabs].filter(([, v]) => v && now - v.time < 3500)
    .sort((a, b) => rank(b) - rank(a));
  selected = best?.[0];
  if (!best) return;
  const state = best[1].state;
  let json = JSON.stringify(state);
  if(state.art && new TextEncoder().encode(json).length>4096){
    delete state.art;
    json=JSON.stringify(state);
  }
  if(json.length>1000 && new TextEncoder().encode(json).length>4096)return;
  const cover=best[1].cover;
  const changed=supportsCover && cover!==lastCover;
  if (changed || json !== last || now - sent >= 1200) {
    native.postMessage(changed?{...state,cover}:state);
    if(changed)lastCover=cover;
    last = json;
    sent = now;
  }
}

function start() {
  if (native || !tabs.size) return;
  const port = native = chrome.runtime.connectNative('ru.neontokyo.music');
  port.onDisconnect.addListener(() => {
    void chrome.runtime.lastError;
    if (native === port) {
      stop();
      setTimeout(start, 4000);
    }
  });
  port.onMessage.addListener(m => {
    if(port===native && m.coverSize===88){
      supportsCover=true;
      publish();
      return;
    }
    const current = tabs.get(selected);
    if (!current || port !== native || Date.now() - current.time >= 3500) return;
    const i = actions.indexOf(m.action);
    if (i >= 0 && (current.state.mask & (1 << i)) && m.key === current.state.key)
      selected.postMessage(m);
  });
  timer = setInterval(() => {
    for (const p of tabs.keys()) p.postMessage({action: 'status'});
  }, 400);
}

chrome.runtime.onConnect.addListener(p => {
  if (p.name !== 'player' || p.sender?.origin !== 'https://music.yandex.ru' ||
      p.sender.frameId !== 0) return;
  tabs.set(p, null);
  p.onMessage.addListener(({cover,...state}) => {
    if (!tabs.has(p)) return;
    const art=cover===undefined?tabs.get(p)?.cover:
      (typeof cover==='string' && cover.length===88*88*6?cover:null);
    tabs.set(p, {state,cover:art||null,time: Date.now()});
    publish();
  });
  p.onDisconnect.addListener(() => {
    tabs.delete(p);
    if (!tabs.size) stop();
    else publish();
  });
  start();
  p.postMessage({action: 'status'});
});
