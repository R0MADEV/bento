// Review state, checkpoints, formatting helpers and the
// project/branch bar, plus the folder browser.
// ── Review state ───────────────────────────────────────────────────────────────

// The review followed: its stream from the daemon (`review-runs.js`).
let reviewSse=null;

let currentPR=null;

let reviewSessionId=null;
// Identifies the review in flight. Shared by the saves it makes as it goes,
// and new for the next one — without it a second review of the same branch
// overwrote the first, taking its report and its resumable session.
let reviewRunId=null;

let reviewSessionAgent=null;

function fmtRelDate(iso){
  try{
    const diff=Date.now()-new Date(iso).getTime();
    const mins=Math.floor(diff/60000);
    if(mins<1)return 'ahora';
    if(mins<60)return mins+'m';
    const hrs=Math.floor(mins/60);
    if(hrs<24)return hrs+'h';
    const days=Math.floor(hrs/24);
    if(days<30)return days+'d';
    return new Date(iso).toLocaleDateString([],{day:'numeric',month:'short'});
  }catch(_){return '';}
}

async function renderReviewHistory(dir){
  const hist=document.getElementById('rv-history');
  if(!hist)return;
  let items=[];
  try{
    const res=await fetch('/api/review/checkpoints'+q+'&cwd='+encodeURIComponent(dir));
    if(res.ok)items=await res.json();
  }catch(_){}
  if(!items.length){hist.style.display='none';return;}
  const currentBase=(document.getElementById('rv-base').value||'').trim();
  hist.innerHTML='';
  hist.style.display='flex';
  items.forEach(item=>{
    const chip=document.createElement('div');
    chip.className='rv-hist-chip'+(item.base===currentBase?' active':'');
    chip.style.cursor='pointer';
    const info=document.createElement('div');
    info.className='rv-hist-chip-info';
    // "desfasada" (stale) = the branch moved since it was made; the report talks about
    // other code. The daemon decides it, the same for all three clients.
    info.innerHTML='<span class="rv-hist-chip-branch">'+esc(item.branch||item.base)+'</span>'
      +(item.saved_at?'<span class="rv-hist-chip-date">'+esc(fmtRelDate(item.saved_at))+'</span>':'')
      +(item.stale?'<span class="rv-hist-chip-stale" title="La rama se movió desde esta review">desfasada</span>':'');
    info.onclick=()=>{
      document.getElementById('rv-base').value=item.base;
      // This run, not the branch's newest: several reviews of one branch are
      // kept now, so asking by base alone would always reopen the last.
      void restoreReviewCheckpoint(dir,item.base,item.run_id,item.stale);
      void renderReviewHistory(dir);
    };
    const del=document.createElement('button');
    del.className='rv-hist-chip-del';
    del.textContent='×';
    del.title='Eliminar review';
    del.onclick=async ev=>{
      ev.stopPropagation();
      // Naming the run matters: by base alone the delete missed the file and
      // the chip came back on the next listing.
      const run=item.run_id?'&run_id='+encodeURIComponent(item.run_id):'';
      try{await fetch('/api/review/checkpoint'+q+'&cwd='+encodeURIComponent(dir)+'&base='+encodeURIComponent(item.base)+run,{method:'DELETE'});}catch(_){}
      if(item.base===currentBase){
        const out=document.getElementById('rv-output');
        if(out){out.className='empty-state';out.innerHTML='<div class="rv-placeholder">Elige un proyecto y una rama base<br>para iniciar la revisión.</div>';}
      }
      await renderReviewHistory(dir);
    };
    chip.append(info,del);
    hist.append(chip);
  });
}

async function restoreReviewCheckpoint(dir,base,runId,stale){
  const out=document.getElementById('rv-output');
  if(!out)return;
  try{
    const res=await fetch('/api/review/checkpoint'+q+'&cwd='+encodeURIComponent(dir)+(base?'&base='+encodeURIComponent(base):'')
      +(runId?'&run_id='+encodeURIComponent(runId):''));
    if(!res.ok){
      hideChat();
      out.className='empty-state';
      out.innerHTML='<div class="rv-placeholder">Elige un proyecto y una rama base<br>para iniciar la revisión.</div>';
      return;
    }
    const cp=await res.json();
    // The review on screen: a question goes to it, with its own session.
    reviewRunId=cp.run_id||null;
    reviewSessionId=cp.session_id||null;
    out.className='rv-md';
    // The same thing the chip in the history says, repeated here: it's when reading
    // the report that it matters that it talks about other code.
    const warning=stale?'<div class="rv-stale">Esta review es de un commit que la rama ya dejó atrás.</div>':'';
    out.innerHTML=warning+mdToHtml(cp.content||'');
    showChat();
  }catch(_){}
}

function cwd(){return document.getElementById('rv-project').value}

// ── Output expand ──────────────────────────────────────────────────────────────

function toggleOutputExpand(){
  const wrap=document.getElementById('rv-output-wrap');
  const btn=document.getElementById('rv-expand-btn');
  const expanded=wrap.classList.toggle('expanded');
  btn.textContent=expanded?'✕':'⤢';
}

// ── Chat / follow-up ask ───────────────────────────────────────────────────────

// ── Helpers ────────────────────────────────────────────────────────────────────

// Margin in px within which the user is considered still "stuck" to the bottom.

const SCROLL_PIN_SLACK=40;

function isPinnedToBottom(el){
  return el.scrollHeight-el.scrollTop-el.clientHeight<=SCROLL_PIN_SLACK;
}

// Writes new content and only scrolls to the bottom if the user was already there.

// Measure BEFORE mutating: once scrollHeight grows nobody is "stuck" anymore.

function appendPinned(el,render){
  const wasPinned=isPinnedToBottom(el);
  render();
  if(wasPinned)el.scrollTop=el.scrollHeight;
}

// A streamed answer comes in many chunks, and painting each one turned the
// whole text into HTML again: the chunks of a frame are painted once, with the
// latest render asked for.
const pinnedRenders=new WeakMap();
function paintPinnedSoon(el,render){
  const isQueued=pinnedRenders.has(el);
  pinnedRenders.set(el,render);
  if(isQueued)return;
  requestAnimationFrame(()=>{
    const latest=pinnedRenders.get(el);
    pinnedRenders.delete(el);
    if(latest)appendPinned(el,latest);
  });
}

function fmtDate(iso){
  const d=new Date(iso);
  return d.toLocaleDateString()+' '+d.toLocaleTimeString([],{hour:'2-digit',minute:'2-digit'});
}

// ── Highlighting ────────────────────────────────────────────────────────────
// Each line's code comes as tokens from the daemon (`bento_syntax`), the
// same words the cli and the app colour with: here they are only painted.
function codeHtml(line){
  if(!line.tokens||!line.tokens.length)return esc(line.text);
  let html='';
  for(const token of line.tokens){
    const text=esc(token.text);
    html+=token.kind==='plain'?text:`<span class="sh-${token.kind}">${text}</span>`;
  }
  return html;
}

// The diff in one column, with the lines the daemon numbers
// (`bento_review::diff_lines`), same as for the desktop and the cli: the
// number is what a comment is anchored to and it isn't counted here.
async function fetchDiffLines(text){
  const res=await fetch('/api/review/diff/lines'+q,{method:'POST',body:text});
  if(!res.ok)throw new Error('lines '+res.status);
  return res.json();
}

const LINE_CLASS={added:'dl-add',removed:'dl-del',context:'dl-ctx'};
const LINE_SIGN={added:'+',removed:'-',context:' '};

// Carries file and line where GitHub anchors a comment: added lines and
// context, which are in the new version. Deleted lines and headers don't.
function renderLines(lines, path){
  let html='';
  for(const line of lines){
    if(line.kind==='header'){html+=`<span class="dl dl-hdr">${esc(line.text)}</span>`;continue}
    if(line.kind==='hunk'){html+=`<span class="dl dl-hunk">${esc(line.text)}</span>`;continue}
    const file=line.file||path||'';
    const anchored=line.kind!=='removed';
    const at=anchored?` data-file="${esc(file)}" data-line="${line.newNo}"`:'';
    const no=anchored?String(line.newNo):'';
    html+=`<span class="dl ${LINE_CLASS[line.kind]}"${at}><span class="dl-no">${no}</span>${esc(LINE_SIGN[line.kind])}${codeHtml(line)}</span>`;
  }
  return html;
}

// The same diff in two columns: old on the left and new on the
// right, with deletions and additions paired on the same row. It's what
// the desktop and the cli do; on the phone the table scrolls
// sideways, which is the only thing that changes when the screen is too narrow.
// The rows are counted by the daemon (`bento_review::diff_lines`), same as for
// the desktop and the cli: the line number is what a comment is anchored
// to, and it has to be the same in all three.
async function fetchSplitRows(text){
  const res=await fetch('/api/review/diff/split'+q,{method:'POST',body:text});
  if(!res.ok)throw new Error('split '+res.status);
  return res.json();
}

function renderSplitRows(rows, path){
  // The new side carries which file and which line it maps to: it's what
  // whoever comments needs without counting rows from the top.
  const cell=(side,extra,line,anchor)=>{
    const file=line.file||path||'';
    const no=side==='left'?line.oldNo:line.newNo;
    const at=anchor?` data-file="${esc(file)}" data-line="${no}"`:'';
    return `<div class="split-cell split-${side}${extra}"${at}><span class="dl-no">${no}</span>${codeHtml(line)}</div>`;
  };
  const empty=side=>`<div class="split-cell split-${side} split-empty"></div>`;
  const rowHtml=({left,right})=>{
    const kind=(left||right).kind;
    if(kind==='header')return `<div class="dl dl-hdr">${esc(left.text)}</div>`;
    if(kind==='hunk')return `<div class="dl dl-hunk">${esc(left.text)}</div>`;
    if(kind==='context')return `<div class="split-row">${cell('left','',left)}${cell('right',' split-ctx-right',right,true)}</div>`;
    const l=left?cell('left',' split-del',left):empty('left');
    const r=right?cell('right',' split-add',right,true):empty('right');
    return `<div class="split-row">${l}${r}</div>`;
  };
  let html='';
  for(const row of rows)html+=rowHtml(row);
  return html;
}

// The diff in whichever view is set, with the daemon's lines. If it doesn't
// answer, the diff is shown as-is: without anchors, which beats commenting
// on a miscounted line.
async function diffHtml(text,path){
  try{
    if(splitView)return {html:renderSplitRows(await fetchSplitRows(text),path)};
    return {html:renderLines(await fetchDiffLines(text),path)};
  }catch(_){return {html:`<pre class="dl-raw">${esc(text)}</pre>`}}
}

function mdToHtml(text){
  // Escape first so any HTML in the reviewed content (diff text, AI output) can't
  // inject markup — the markdown syntax below (#, *, `, -) survives esc() untouched.
  text=esc(text);
  text=text.replace(/```[\w]*\n([\s\S]*?)```/g,(_,c)=>'<pre><code>'+c.trim()+'</code></pre>');
  text=text.replace(/`([^`]+)`/g,(_,c)=>'<code>'+c+'</code>');
  text=text.replace(/^### (.+)$/gm,'<h3>$1</h3>');
  text=text.replace(/^## (.+)$/gm,'<h2>$1</h2>');
  text=text.replace(/^# (.+)$/gm,'<h2>$1</h2>');
  text=text.replace(/\*\*(.+?)\*\*/g,'<strong>$1</strong>');
  text=text.replace(/\*(.+?)\*/g,'<em>$1</em>');
  text=text.replace(/^[-*] (.+)$/gm,'<li>$1</li>');
  text=text.replace(/(<li>.*<\/li>\n?)+/g,'<ul>$&</ul>');
  text=text.replace(/^(?!<[hup]|<\/|<li)(.+)$/gm,'<p>$1</p>');
  text=text.replace(/\n{2,}/g,'');
  return text;
}

// ── Review sub-tab switching ───────────────────────────────────────────────────

function switchReviewTab(name){
  document.querySelectorAll('.rv-tab').forEach((t,i)=>{
    const names=['ai','files','prs'];
    t.classList.toggle('active',names[i]===name);
  });
  document.querySelectorAll('.rv-subpage').forEach(p=>p.classList.remove('active'));
  document.getElementById('rv-page-'+name).classList.add('active');
  if(name==='prs' && cwd()) loadPRs();
}

// What was followed for the project being left: a review still streaming
// painted over the new project's report, and its questions went to the old
// run. Only the following stops: the reviews are the daemon's and go on.
function leaveRunningWork(){
  if(typeof reviewSse!=='undefined'&&reviewSse)stopFollowing();
  if(typeof askSse!=='undefined'&&askSse){askSse.close();askSse=null;}
}

function onProjectChange(){
  const dir=cwd();
  if(!dir) return;
  localStorage.setItem(PROJECT_KEY,dir);
  leaveRunningWork();
  if(typeof forgetRuns==='function')forgetRuns();
  loadBranches(dir);
  if(typeof loadTargets==='function')void loadTargets(dir);
  // What to compare against is the daemon's to say, as for every client.
  void fetch('/api/review/base'+q+'&cwd='+encodeURIComponent(dir))
    .then(res=>res.ok?res.json():null)
    .then(base=>{
      // Without an answer the field stays empty and the daemon decides.
      if(!base)return;
      document.getElementById('rv-base').value=base;
      document.getElementById('rv-files-base').value=base;
    })
    .catch(()=>{});
  document.getElementById('rv-branch-info').style.display='none';
  document.getElementById('rv-files-list').innerHTML='<div class="empty">Selecciona un proyecto y pulsa Ver.</div>';
  // The working tree's review: of the branch checked out, which the daemon knows.
  void restoreReviewCheckpoint(dir,'');
  void loadReviewContext();
  void renderReviewHistory(dir);
  initAgentUi();
  const tab=document.querySelector('.rv-tab.active');
  const idx=[...document.querySelectorAll('.rv-tab')].indexOf(tab);
  if(idx===2) loadPRs();
}

async function loadBranches(dir){
  try{
    const r=await fetch('/api/review/branches'+q+'&cwd='+encodeURIComponent(dir));
    if(!r.ok) return;
    const branches=await r.json();
    const dl=document.getElementById('rv-branches-datalist');
    dl.innerHTML=branches.map(b=>`<option value="${esc(b)}">`).join('');
  }catch(_){}
}

// ── Projects loader ────────────────────────────────────────────────────────────

// The projects Tasks lists (those registered in the core), as in every
// client; the one picked last is kept in this browser, and the folder
// browser still opens any other folder.
const PROJECT_KEY='bento.review.project';

async function loadProjects(){
  const sel=document.getElementById('rv-project');
  try{
    const r=await fetch('/api/tasks'+q);
    if(!r.ok){sel.innerHTML='<option value="">Sin proyectos</option>';return}
    const ps=await r.json();
    if(!ps.length){sel.innerHTML='<option value="">Sin proyectos: añádelos en Tareas</option>';return}
    const prev=sel.value||localStorage.getItem(PROJECT_KEY)||'';
    let options='';
    for(const p of ps){
      // The branch its own folder has checked out, which the header shows.
      const main=(p.tasks||[]).find(task=>task.isMain);
      options+=`<option value="${esc(p.repo)}" data-branch="${esc(main?.branch||'')}">${esc(p.name)}</option>`;
    }
    sel.innerHTML=options;
    if(prev && [...sel.options].some(o=>o.value===prev)) sel.value=prev;
  }catch(_){sel.innerHTML='<option value="">Error al cargar</option>'}
}

// ── AI Review ──────────────────────────────────────────────────────────────────

// ── Agent selector ─────────────────────────────────────────────────────────────

// ── Files ──────────────────────────────────────────────────────────────────────

// ── PRs ────────────────────────────────────────────────────────────────────────

// ── PR Diff ────────────────────────────────────────────────────────────────────

// ── PR Comments ────────────────────────────────────────────────────────────────

// ── Submit review ──────────────────────────────────────────────────────────────

// ── Folder browser ────────────────────────────────────────────────────────────

let folderCurrentPath = '';

function openFolderBrowser(){
  document.getElementById('rv-folder-view').classList.add('on');
  const startPath=cwd()||'';
  browseDir(startPath||null);
}

function closeFolderBrowser(){
  document.getElementById('rv-folder-view').classList.remove('on');
}

async function browseDir(path){
  const el=document.getElementById('rv-folder-list');
  el.innerHTML='<div class="empty">Cargando&#8230;</div>';
  try{
    const url='/api/fs/dirs'+q+(path?'&path='+encodeURIComponent(path):'');
    const r=await fetch(url);
    if(!r.ok){el.innerHTML='<div class="empty err-msg">Error al leer directorio.</div>';return}
    const data=await r.json();
    folderCurrentPath=data.path;
    document.getElementById('rv-folder-path').textContent=data.path;
    let html='';
    if(data.parent){
      html+=`<div class="dir-item dir-up" data-path="${esc(data.parent)}"><span style="font-size:18px">&#8593;</span><span class="dir-name">.. subir</span></div>`;
    }
    if(data.dirs.length){
      for(const d of data.dirs){
        const full=data.path.replace(/\/$/,'')+'/'+d;
        html+=`<div class="dir-item" data-path="${esc(full)}"><span style="font-size:18px">&#128193;</span><span class="dir-name">${esc(d)}</span><span class="dir-arrow">&#8250;</span></div>`;
      }
    } else {
      html+='<div class="empty" style="padding-top:20px">Sin subcarpetas.</div>';
    }
    el.innerHTML=html;
    el.querySelectorAll('.dir-item[data-path]').forEach(item=>{
      item.addEventListener('click',()=>browseDir(item.dataset.path));
    });
  }catch(e){el.innerHTML='<div class="empty err-msg">Error de conexión.</div>'}
}

function selectFolder(){
  if(!folderCurrentPath) return;
  const sel=document.getElementById('rv-project');
  let opt=[...sel.options].find(o=>o.value===folderCurrentPath);
  if(!opt){
    opt=new Option(folderCurrentPath,folderCurrentPath);
    sel.appendChild(opt);
  }
  sel.value=folderCurrentPath;
  closeFolderBrowser();
  onProjectChange();
}
