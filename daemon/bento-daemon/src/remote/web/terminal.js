// ── Terminal state ─────────────────────────────────────────────────────────────
let ws,term,fit,search,ro,reconnTimer,reconnDelay,activeId,activeTitle,leaving=false;

// Search what's already been output, with the same addon the desktop uses. An
// empty string doesn't search: xterm treats it as "everything" and jumps at random.
function searchTerminal(addon,term_,backwards){
  if(!addon||!term_.trim())return;
  if(backwards)addon.findPrevious(term_);
  else addon.findNext(term_);
}

function toggleSearch(){
  const bar=document.getElementById('tsearch');
  const open=bar.style.display!=='flex';
  bar.style.display=open?'flex':'none';
  if(open)document.getElementById('tsearch-input').focus();
  else if(term)term.focus();
}

function onSearchKey(e){
  if(e.key==='Escape'){toggleSearch();return}
  if(e.key!=='Enter')return;
  e.preventDefault();
  searchTerminal(search,document.getElementById('tsearch-input').value,e.shiftKey);
}

// ── Terminals ─────────────────────────────────────────────────────────────────

// Typing takes the size back when another client changed it: the daemon
// does it (`bento_core::pty::size_to_claim`).
function s(d){if(ws&&ws.readyState===1)ws.send(d)}

function sendInp(){
  const inp=document.getElementById('inp');
  s(inp.value+'\r');inp.value='';inp.focus();
}

document.getElementById('inp').addEventListener('keydown',e=>{
  if(e.key==='Enter'){e.preventDefault();sendInp()}
});

// What the list shows now, to leave it alone when nothing changed.
let listShown=null;
async function load(){
  const el=document.getElementById('list');
  try{
    const r=await fetch('/api/terminals'+q);
    if(!r.ok){el.innerHTML='<div class="empty err-msg">Token inválido.</div>';return}
    // The general terminals only: the daemon leaves a task's docked ones out.
    const ts=await r.json();
    if(!ts.length){el.innerHTML='<div class="empty">No hay terminales abiertos.<br>Abre un agente o terminal en Bento.</div>';return}
    // Rebuilt only when what it shows changed: replacing it every few seconds
    // could take a button away from under a finger about to tap it.
    const shown=JSON.stringify(ts);
    if(shown===listShown&&el.querySelector('.tb'))return;
    listShown=shown;
    el.innerHTML='<div class="list-head">Terminales activos</div>';
    ts.forEach(t=>{
      const b=document.createElement('button');
      b.className='tb';
      const sub=t.branch?'⎷ '+t.branch+(t.cwd?' · '+t.cwd:''):t.cwd||'';
      const calling=TONE_WORDS[t.tone]||'';
      b.innerHTML='<span class="tb-ico">&#11035;</span><div class="tb-info"><div class="tb-name">'+esc(t.title||t.id)+'</div><div class="tb-cwd">'+esc(sub)+'</div></div><span class="tb-activity">'+esc(calling)+'</span><span class="tb-arrow">&#8250;</span>';
      b.onclick=()=>attach(t.id,t.title||t.id);
      el.appendChild(b);
    });
  }catch(e){el.innerHTML='<div class="empty err-msg">No se pudo conectar al daemon.</div>'}
}

// How loud a terminal's row is, as the core says (`bento_core::activity::tone`):
// it rang, or went quiet mid-work. Only worded here.
const TONE_WORDS={calling:'te llama',waiting:'esperándote'};

// The same terminal can be open in the app and in the CLI: it has ONE single
// size, the one the daemon says (`sharedSize`), and everyone paints it at that so
// what the agent draws lands in the same cells. This client asks for its own
// (`ownSize`) when it's the one being used: on open, on screen rotation and
// on typing.
let ownSize=null,sharedSize=null;
// Output held while a synchronized frame is open (frames.js), per connection.
let frames=null;
// The size asked for once the box stops changing: the keyboard opening or the
// URL bar moving changes the height many times a second, and each size sent
// made the program inside repaint its whole screen.
const RESIZE_SETTLE_MS=150;
let resizeTimer=null;
function askResize(){
  clearTimeout(resizeTimer);
  resizeTimer=setTimeout(()=>{resizeTimer=null;sendResize()},RESIZE_SETTLE_MS);
}
function drawAtSharedSize(){
  const grid=sharedSize||ownSize;
  if(term&&grid&&(term.rows!==grid.rows||term.cols!==grid.cols))term.resize(grid.cols,grid.rows);
}
function sendResize(){
  const fitting=fit&&fit.proposeDimensions();
  if(fitting&&fitting.rows>0&&fitting.cols>0)ownSize={rows:fitting.rows,cols:fitting.cols};
  if(ws&&ws.readyState===1&&ownSize)
    ws.send(JSON.stringify({type:'resize',rows:ownSize.rows,cols:ownSize.cols}));
  drawAtSharedSize();
}

function connect(id){
  if(leaving)return;
  const dot=document.getElementById('dot');
  const socket=new WebSocket((location.protocol==='https:'?'wss':'ws')+'://'+location.host+'/ws/'+id+q);
  ws=socket;
  if(frames)frames.stop();
  frames=makeFrameBuffer(text=>{if(term)term.write(text)});
  const paint=frames;
  // A socket left behind (going back, opening another) says nothing more:
  // its late close reconnected to the old terminal over the new one.
  const isCurrent=()=>ws===socket;
  ws.onopen=()=>{if(!isCurrent())return;dot.className='';reconnDelay=1000;sendResize()};
  ws.onmessage=e=>{
    if(!isCurrent())return;
    if(typeof e.data==='string'){
      // The daemon's own messages are JSON objects; output rarely starts like
      // one, so it isn't parsed for nothing on every chunk.
      if(e.data.startsWith('{"type":')){
        try{
          const msg=JSON.parse(e.data);
          if(msg.type==='title'){activeTitle=msg.value;document.getElementById('ttitle').textContent=msg.value;return}
          if(msg.type==='exit'){goBack();return}
          if(msg.type==='size'){sharedSize={rows:msg.rows,cols:msg.cols};drawAtSharedSize();return}
        }catch(_){}
      }
      paint.feed(e.data);
    }else{term&&term.write(new Uint8Array(e.data))}
  };
  ws.onclose=()=>{
    if(leaving||!isCurrent())return;
    dot.className='off';
    term&&term.write('\r\n\x1b[33m[reconectando en '+(reconnDelay/1000)+'s…]\x1b[0m\r\n');
    reconnTimer=setTimeout(()=>connect(id),reconnDelay);
    reconnDelay=Math.min(reconnDelay*2,16000);
  };
}

// On mobile there's no `wheel` event, the only one xterm translates, so the finger
// moved nothing. We don't reimplement scrolling: xterm already decides well per case
// (normal scrollback, arrows in alt-screen honouring applicationCursorKeys, or
// SGR events if the TUI captures the mouse), and it accumulates partial scrolling.
// Synthesizing the wheel the browser doesn't emit is enough.
function enableTouchScroll(el){
  // Once per box: it stays while terminals come and go, and its handlers
  // act on whichever is open (`term`).
  if(el.dataset.touchScroll)return;
  el.dataset.touchScroll='on';
  let lastY=null;
  el.addEventListener('touchstart',e=>{
    if(e.touches.length!==1)return;
    lastY=e.touches[0].clientY;
  },{passive:true});
  el.addEventListener('touchmove',e=>{
    const isTrackingOneFinger=lastY!==null&&e.touches.length===1;
    if(!isTrackingOneFinger||!term||!term.element)return;
    const t=e.touches[0];
    // Finger moving up (y decreases) = positive deltaY = scroll down.
    const deltaY=lastY-t.clientY;
    lastY=t.clientY;
    if(!deltaY)return;
    // Dispatched on the innermost node so it reaches all its ancestors:
    // xterm's listener hangs off the container and events only bubble.
    const target=term.element.querySelector('.xterm-screen')||term.element;
    target.dispatchEvent(new WheelEvent('wheel',{
      deltaY,deltaMode:0,bubbles:true,cancelable:true,
      clientX:t.clientX,clientY:t.clientY,
    }));
    e.preventDefault();
  },{passive:false});
  const stop=()=>{lastY=null};
  el.addEventListener('touchend',stop,{passive:true});
  el.addEventListener('touchcancel',stop,{passive:true});
}

function attach(id,title){
  leaving=false;activeId=id;activeTitle=title;reconnDelay=1000;ownSize=null;sharedSize=null;
  document.getElementById('page-terminals').style.display='none';
  document.getElementById('tabbar').style.display='none';
  const viewEl=document.getElementById('view');
  viewEl.style.display='flex';
  document.getElementById('ttitle').textContent=title;
  document.getElementById('dot').className='off';

  const con=document.getElementById('tcon');
  con.innerHTML='';
  term=new Terminal({fontSize:terminalFontSize(),fontFamily:'Menlo,Monaco,"Cascadia Code",monospace',theme:{background:'#000000',foreground:'#e2e8f8',cursor:'#a78bfa',selectionBackground:'#3a3a5c'},convertEol:false,cursorBlink:true,scrollback:2000});
  fit=new FitAddon.FitAddon();
  term.loadAddon(fit);
  // Search is optional: if the addon didn't load, the terminal works the same.
  search=window.SearchAddon?new window.SearchAddon.SearchAddon():null;
  if(search)term.loadAddon(search);
  term.open(con);fit.fit();
  enableTouchScroll(con);
  term.onData(d=>s(d));
  ro=new ResizeObserver(()=>{if(fit)askResize()});
  ro.observe(con);
  connect(id);
}

// Set when the terminal was opened from the reviews (`review-runs.js`).
let backToReview=false;

function goBack(){
  const bar=document.getElementById('tsearch');
  if(bar)bar.style.display='none';
  leaving=true;clearTimeout(reconnTimer);clearTimeout(resizeTimer);
  if(typeof leaveReviewReport==='function')leaveReviewReport();
  if(frames){frames.stop();frames=null}
  if(ro){ro.disconnect();ro=null}
  if(ws){ws.close();ws=null}
  if(term){term.dispose();term=null}
  document.getElementById('view').style.display='none';
  document.getElementById('tabbar').style.display='flex';
  if(backToReview){
    backToReview=false;
    switchTab('review');
    return;
  }
  document.getElementById('page-terminals').style.display='flex';
  const nb=document.getElementById('newbtn');
  nb.textContent='+ Nueva terminal';nb.disabled=false;
  load();
}

async function renameTerminal(){
  if(!activeId)return;
  const name=prompt('Nombre de la terminal',activeTitle||'');
  if(name===null||!name.trim())return;
  try{
    await fetch('/api/terminals/'+encodeURIComponent(activeId)+q,{
      method:'PATCH',
      headers:{'content-type':'application/json'},
      body:JSON.stringify({title:name.trim()}),
    });
    // The daemon notifies everyone on its own; this is just to avoid waiting.
    activeTitle=name.trim();
    document.getElementById('ttitle').textContent=activeTitle;
  }catch(_){}
}

async function killTerminal(){
  if(!activeId)return;
  if(!confirm('&#191;Cerrar "'+activeTitle+'"?'))return;
  try{await fetch('/api/terminals/'+encodeURIComponent(activeId)+q,{method:'DELETE'})}catch(_){}
  goBack();
}

// Where and with what to open the new one. Without a project, the daemon opens it
// wherever it decides (home); without a profile, with the usual shell. The profile id
// is sent, not the shell: the shell comes from what was already saved, not from the network.
function newTerminalUrl(cwd,profile){
  return '/api/terminals'+q
    +(cwd?'&cwd='+encodeURIComponent(cwd):'')
    +(profile?'&profile='+encodeURIComponent(profile):'');
}

// Which shell. With no saved profiles it asks nothing.
async function pickProfile(){
  let profiles=[];
  try{
    const r=await fetch('/api/profiles'+q);
    if(r.ok)profiles=await r.json();
  }catch(_){}
  if(!profiles.length)return null;
  const names=profiles.map((p,i)=>(i+1)+') '+p.name+' · '+p.shell);
  const answer=prompt('¿Con qué perfil?\n\n0) El de siempre\n'+names.join('\n'),'0');
  if(answer===null)return undefined;
  const index=parseInt(answer,10);
  return (index>=1&&index<=profiles.length)?profiles[index-1].id:null;
}

// Projects are the directories where terminals are already open, which is
// where you actually want to open another one.
async function pickProject(){
  let projects=[];
  try{
    const r=await fetch('/api/projects'+q);
    if(r.ok)projects=await r.json();
  }catch(_){}
  if(!projects.length)return null;
  const names=[];
  for(const [i,p] of projects.entries()){
    const branch=p.branch?' · '+p.branch:'';
    names.push((i+1)+') '+p.cwd+branch);
  }
  const answer=prompt('¿Dónde la abro?\n\n0) Mi carpeta\n'+names.join('\n'),'0');
  if(answer===null)return undefined;
  const index=parseInt(answer,10);
  return (index>=1&&index<=projects.length)?projects[index-1].cwd:null;
}

async function newTerminal(){
  const btn=document.getElementById('newbtn');
  const cwd=await pickProject();
  if(cwd===undefined)return;
  const profile=await pickProfile();
  if(profile===undefined)return;
  btn.textContent='Abriendo…';btn.disabled=true;
  try{
    const r=await fetch(newTerminalUrl(cwd,profile),{method:'POST'});
    if(!r.ok){btn.textContent='+ Nueva terminal';btn.disabled=false;return}
    const {id}=await r.json();
    await load();attach(id,id);
  }catch(e){btn.textContent='+ Nueva terminal';btn.disabled=false}
}

// ── Init ───────────────────────────────────────────────────────────────────────
// Refreshed only while on screen: a page left in the background kept asking.
function listIsWatched(){
  const page=document.getElementById('page-terminals');
  if(!page||document.hidden) return false;
  return page.style.display!=='none';
}
load();
setInterval(()=>{if(listIsWatched()) load();},3000);
document.addEventListener('visibilitychange',()=>{if(listIsWatched()) load();});

// Text size of the terminal (A− / A+ in its top bar, text-size.js): xterm
// draws its own text, so its font size changes instead of a CSS zoom.
const TERMINAL_BASE_FONT=13;
function terminalFontSize(){
  const saved=Number.parseFloat(localStorage.getItem('bento.textScale.terminal')||'');
  if(!Number.isFinite(saved))return TERMINAL_BASE_FONT;
  return Math.round(TERMINAL_BASE_FONT*saved*10)/10;
}
window.addEventListener('bento:text-scale',e=>{
  if(!e.detail||e.detail.key!=='terminal'||!term)return;
  term.options.fontSize=Math.round(TERMINAL_BASE_FONT*e.detail.scale*10)/10;
  if(fit)fit.fit();
});
