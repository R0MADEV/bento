// ── Terminal state ─────────────────────────────────────────────────────────────
let ws,term,fit,search,ro,reconnTimer,reconnDelay,activeId,activeTitle,leaving=false;

// Buscar en lo que ya salió, con el mismo addon que usa el escritorio. Una
// cadena vacía no busca: xterm la trata como "todo" y salta al azar.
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

function s(d){claimSizeIfTaken();if(ws&&ws.readyState===1)ws.send(d)}

function sendInp(){
  const inp=document.getElementById('inp');
  s(inp.value+'\r');inp.value='';inp.focus();
}

document.getElementById('inp').addEventListener('keydown',e=>{
  if(e.key==='Enter'){e.preventDefault();sendInp()}
});

async function load(){
  const el=document.getElementById('list');
  try{
    const r=await fetch('/api/terminals'+q);
    if(!r.ok){el.innerHTML='<div class="empty err-msg">Token inválido.</div>';return}
    // The general terminals only: the daemon leaves a task's docked ones out.
    const ts=await r.json();
    if(!ts.length){el.innerHTML='<div class="empty">No hay terminales abiertos.<br>Abre un agente o terminal en Bento.</div>';return}
    el.innerHTML='<div class="list-head">Terminales activos</div>';
    ts.forEach(t=>{
      const b=document.createElement('button');
      b.className='tb';
      const sub=t.branch?'⎷ '+t.branch+(t.cwd?' · '+t.cwd:''):t.cwd||'';
      const calling=ATTENTION_WORDS[t.attention]||'';
      b.innerHTML='<span class="tb-ico">&#11035;</span><div class="tb-info"><div class="tb-name">'+esc(t.title||t.id)+'</div><div class="tb-cwd">'+esc(sub)+'</div></div><span class="tb-activity">'+esc(calling)+'</span><span class="tb-arrow">&#8250;</span>';
      b.onclick=()=>attach(t.id,t.title||t.id);
      el.appendChild(b);
    });
  }catch(e){el.innerHTML='<div class="empty err-msg">No se pudo conectar al daemon.</div>'}
}

// Why a terminal calls for the user, as the core says (`bento_core::activity`):
// it rang, or went quiet mid-work. Only worded here.
const ATTENTION_WORDS={bell:'te llama',waiting:'esperándote'};

// La misma terminal puede estar abierta en la app y en el CLI: tiene UN solo
// tamaño, el que dice el daemon (`sharedSize`), y todos la pintan a ese para que
// lo que dibuja el agente caiga en las mismas celdas. Este cliente pide el suyo
// (`ownSize`) cuando es el que se está usando: al abrir, al girar la pantalla y
// al escribir.
let ownSize=null,sharedSize=null;
function sameSize(a,b){return !!a&&!!b&&a.rows===b.rows&&a.cols===b.cols}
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
function claimSizeIfTaken(){
  if(sharedSize&&ownSize&&!sameSize(sharedSize,ownSize))sendResize();
}

function connect(id){
  if(leaving)return;
  const dot=document.getElementById('dot');
  ws=new WebSocket((location.protocol==='https:'?'wss':'ws')+'://'+location.host+'/ws/'+id+q);
  ws.onopen=()=>{dot.className='';reconnDelay=1000;sendResize()};
  ws.onmessage=e=>{
    if(typeof e.data==='string'){
      try{
        const msg=JSON.parse(e.data);
        if(msg.type==='title'){activeTitle=msg.value;document.getElementById('ttitle').textContent=msg.value;return}
        if(msg.type==='exit'){goBack();return}
        if(msg.type==='size'){sharedSize={rows:msg.rows,cols:msg.cols};drawAtSharedSize();return}
      }catch(_){}
      term&&term.write(e.data);
    }else{term&&term.write(new Uint8Array(e.data))}
  };
  ws.onclose=()=>{
    if(leaving)return;
    dot.className='off';
    term&&term.write('\r\n\x1b[33m[reconectando en '+(reconnDelay/1000)+'s…]\x1b[0m\r\n');
    reconnTimer=setTimeout(()=>connect(id),reconnDelay);
    reconnDelay=Math.min(reconnDelay*2,16000);
  };
}

// En móvil no existe el evento `wheel`, único que xterm traduce, así que el dedo
// no movía nada. No reimplementamos el scroll: xterm ya decide bien según el caso
// (scrollback normal, flechas en alt-screen respetando applicationCursorKeys, o
// eventos SGR si la TUI captura el ratón), y acumula el desplazamiento parcial.
// Basta con sintetizar el wheel que el navegador no emite.
function enableTouchScroll(el){
  let lastY=null;
  el.addEventListener('touchstart',e=>{
    if(e.touches.length!==1)return;
    lastY=e.touches[0].clientY;
  },{passive:true});
  el.addEventListener('touchmove',e=>{
    const isTrackingOneFinger=lastY!==null&&e.touches.length===1;
    if(!isTrackingOneFinger||!term||!term.element)return;
    const t=e.touches[0];
    // Dedo hacia arriba (y decrece) = deltaY positivo = scroll hacia abajo.
    const deltaY=lastY-t.clientY;
    lastY=t.clientY;
    if(!deltaY)return;
    // Se despacha en el nodo más interno para que alcance a todos sus ancestros:
    // el listener de xterm cuelga del contenedor y los eventos solo burbujean.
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
  term=new Terminal({fontSize:13,fontFamily:'Menlo,Monaco,"Cascadia Code",monospace',theme:{background:'#000000',foreground:'#e2e8f8',cursor:'#a78bfa',selectionBackground:'#3a3a5c'},convertEol:false,cursorBlink:true,scrollback:2000});
  fit=new FitAddon.FitAddon();
  term.loadAddon(fit);
  // El buscador es opcional: si el addon no cargó, el terminal funciona igual.
  search=window.SearchAddon?new window.SearchAddon.SearchAddon():null;
  if(search)term.loadAddon(search);
  term.open(con);fit.fit();
  enableTouchScroll(con);
  term.onData(d=>s(d));
  ro=new ResizeObserver(()=>{if(fit)sendResize()});
  ro.observe(con);
  connect(id);
}

function goBack(){
  const bar=document.getElementById('tsearch');
  if(bar)bar.style.display='none';
  leaving=true;clearTimeout(reconnTimer);
  if(ro){ro.disconnect();ro=null}
  if(ws){ws.close();ws=null}
  if(term){term.dispose();term=null}
  document.getElementById('view').style.display='none';
  document.getElementById('tabbar').style.display='flex';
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
    // El daemon avisa a todos por su cuenta; esto es solo para no esperar.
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

// Dónde y con qué abrir la nueva. Sin proyecto, la abre el daemon donde decida
// (casa); sin perfil, con el shell de siempre. Va el id del perfil y no el
// shell: el shell sale de lo que ya estaba guardado, no de la red.
function newTerminalUrl(cwd,profile){
  return '/api/terminals'+q
    +(cwd?'&cwd='+encodeURIComponent(cwd):'')
    +(profile?'&profile='+encodeURIComponent(profile):'');
}

// Con qué shell. Sin perfiles guardados no pregunta nada.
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

// Los proyectos son los directorios donde ya hay terminales abiertas, que es
// donde de verdad quieres abrir otra.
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
load();
setInterval(()=>{
  if(document.getElementById('page-terminals').style.display!=='none') load();
},3000);
