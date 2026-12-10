// Pull requests: diff, comentarios y enviar una review.
async function loadPRs(){
  const dir=cwd();
  const el=document.getElementById('rv-prs-list');
  if(!dir){el.innerHTML='<div class="empty">Selecciona un proyecto.</div>';return}
  el.innerHTML='<div class="empty">Cargando PRs&#8230;</div>';

  try{
    const r=await fetch('/api/review/prs'+q+'&cwd='+encodeURIComponent(dir));
    if(!r.ok){el.innerHTML='<div class="empty err-msg">'+esc(await r.text())+'</div>';return}
    const prs=await r.json();
    if(!prs.length){el.innerHTML='<div class="empty">No hay PRs abiertos.</div>';return}

    el.innerHTML=prs.map(p=>`
      <div class="pr-item" onclick="openPR(${p.number},${esc(JSON.stringify(p.title))})">
        <span class="pr-number">#${p.number}</span>
        <span class="pr-title-text">${esc(p.title)}</span>
        <span class="pr-meta">${esc(p.headRefName||'')} &middot; ${esc(p.author?.login||'')}</span>
      </div>`).join('');
  }catch(e){el.innerHTML='<div class="empty err-msg">Error de conexión.</div>'}
}

async function openPR(number, title){
  currentPR=number;
  document.getElementById('rv-pr-title').textContent='#'+number+' '+title;
  document.getElementById('rv-pr-view').classList.add('on');

  // reset to Diff tab
  switchPRTab('diff');
  // Las conversaciones antes del diff: se pintan bajo su línea, así que tienen
  // que estar cuando se pinta.
  await loadPRThreads();
  loadPRDiff();
}

function closePRView(){
  document.getElementById('rv-pr-view').classList.remove('on');
  currentPR=null;
}

function switchPRTab(name){
  document.querySelectorAll('.rv-pr-tab').forEach((t,i)=>{
    const names=['diff','comments','submit'];
    t.classList.toggle('active',names[i]===name);
  });
  document.querySelectorAll('.pr-subpage').forEach(p=>p.classList.remove('active'));
  document.getElementById('rv-pr-page-'+name).classList.add('active');
  if(name==='comments') loadPRComments();
}

// A qué fichero y a qué línea del fichero nuevo corresponde cada fila del
// diff, o null donde GitHub no ancla nada: las cabeceras y las líneas borradas,
// que ya no están en la versión nueva.
function diffAnchors(text){
  const anchors=[];
  let file=null,line=0,inHunk=false;
  for(const raw of text.split('\n')){
    if(raw.startsWith('diff --git')){
      const match=raw.match(/ b\/(.+)$/);
      file=match?match[1]:null;inHunk=false;anchors.push(null);continue;
    }
    if(raw.startsWith('@@')){
      const match=raw.match(/\+(\d+)/);
      line=match?parseInt(match[1],10):0;inHunk=true;anchors.push(null);continue;
    }
    if(!inHunk||!file||raw.startsWith('+++')||raw.startsWith('---')){anchors.push(null);continue;}
    if(raw.startsWith('-')){anchors.push(null);continue;}
    anchors.push({file,line});
    line++;
  }
  return anchors;
}

// Un toque en una línea comentable la comenta. El cuerpo por `prompt`, como el
// resto de lo que se escribe desde el teléfono.
async function commentOnLine(anchor){
  const body=prompt('Comentario en '+anchor.file+':'+anchor.line);
  if(!body||!body.trim())return;
  const dir=cwd();
  try{
    const r=await fetch('/api/review/pr/comment'+q+'&cwd='+encodeURIComponent(dir)+'&pr='+currentPR,{
      method:'POST',
      headers:{'content-type':'application/json'},
      body:JSON.stringify({body:body.trim(),file:anchor.file,line:anchor.line}),
    });
    if(r.ok)loadPRComments();
  }catch(_){}
}

// Las conversaciones del PR: los comentarios de línea y cuáles están dadas por
// resueltas. Se leen bajo la línea de la que hablan, no en una lista aparte,
// que es como se revisa en el escritorio y en la CLI.
let prLineComments=[];
let prThreads=[];

async function loadPRThreads(){
  const dir=cwd();
  const at=q+'&cwd='+encodeURIComponent(dir)+'&pr='+currentPR;
  try{
    const [comments,threads,resolved]=await Promise.all([
      fetch('/api/review/pr/line_comments'+at).then(r=>r.ok?r.json():[]),
      fetch('/api/review/pr/threads'+at).then(r=>r.ok?r.json():[]),
      fetch('/api/review/pr/resolved'+at).then(r=>r.ok?r.json():[]),
    ]);
    prLineComments=comments;prThreads=threads;prResolved=new Set(resolved);
  }catch(_){prLineComments=[];prThreads=[];prResolved=new Set()}
}

// Si la conversación de un comentario está resuelta, según GitHub: el daemon
// lo dice (`bento_review::threads::resolved_comment_ids`), como a todos.
let prResolved=new Set();
function isResolved(id){
  return prResolved.has(id);
}

function commentRow(c){
  const mark=isResolved(c.id)?'✓':'💬';
  const who=esc(c.user?.login||'?');
  const when=c.created_at?esc(fmtRelDate(c.created_at)):'';
  return `<div class="pr-line-comment${isResolved(c.id)?' pr-line-comment--resolved':''}">
    <div class="pr-line-comment-head">${mark} <b>${who}</b> <span>${when}</span></div>
    <div class="pr-line-comment-body">${esc(c.body||'')}</div>
    <div class="pr-line-comment-actions">
      <button onclick="replyToComment(${c.id})">Responder</button>
      <button onclick="toggleResolved(${c.id})">${isResolved(c.id)?'Reabrir':'Resolver'}</button>
    </div>
  </div>`;
}

async function replyToComment(id){
  const body=prompt('Responder al comentario');
  if(!body||!body.trim())return;
  const dir=cwd();
  try{
    await fetch('/api/review/pr/reply'+q+'&cwd='+encodeURIComponent(dir)+'&pr='+currentPR,{
      method:'POST',headers:{'content-type':'application/json'},
      body:JSON.stringify({comment_id:id,body:body.trim()}),
    });
  }catch(_){}
  await loadPRThreads();loadPRDiff();
}

async function toggleResolved(id){
  const dir=cwd();
  try{
    await fetch('/api/review/pr/resolve'+q+'&cwd='+encodeURIComponent(dir)+'&pr='+currentPR,{
      method:'POST',headers:{'content-type':'application/json'},
      body:JSON.stringify({comment_id:id,resolved:!isResolved(id)}),
    });
  }catch(_){}
  await loadPRThreads();loadPRDiff();
}

// El diff que se está viendo, para repintarlo al cambiar de vista sin volver
// a pedírselo al daemon.
let prDiffText=null;
// Cada pintado tiene su turno: si mientras llegaban las filas se pidió otro
// (cambiar de vista, otro PR), el que llega tarde no pisa al nuevo.
let prDiffPaint=0;

// Lo comentable se marca aquí y no en `renderDiff`, que lo comparten la review
// y el PR y solo aquí hay un PR al que comentar. En dos columnas la fila que
// se comenta es la celda de la derecha, que es la del fichero nuevo.
async function paintPRDiff(text){
  prDiffText=text;
  const turn=++prDiffPaint;
  const {html,split}=await diffHtml(text);
  if(turn!==prDiffPaint)return;
  const el=document.getElementById('rv-pr-diff-content');
  el.innerHTML=html;

  // Their line is the daemon's to say (`anchor`, `bento_review::pr::comment_line`).
  const commentsOf=(file,line)=>prLineComments.filter(c=>c.path===file && c.anchor===line);
  const wire=(row,anchor,under)=>{
    row.classList.add('dl-commentable');
    row.onclick=()=>commentOnLine(anchor);
    const mine=commentsOf(anchor.file,anchor.line);
    if(mine.length)under.insertAdjacentHTML('afterend',mine.map(commentRow).join(''));
  };

  if(split){
    for(const cell of el.querySelectorAll('.split-cell[data-line]')){
      wire(cell,{file:cell.dataset.file,line:parseInt(cell.dataset.line,10)},cell.parentElement);
    }
    return;
  }
  const anchors=diffAnchors(text);
  [...el.children].forEach((row,index)=>{
    const anchor=anchors[index];
    if(anchor)wire(row,anchor,row);
  });
}

async function loadPRDiff(){
  const dir=cwd();
  const el=document.getElementById('rv-pr-diff-content');
  el.innerHTML='<span class="dl dl-ctx">Cargando diff&#8230;</span>';

  try{
    const r=await fetch('/api/review/pr/diff'+q+'&cwd='+encodeURIComponent(dir)+'&pr='+currentPR);
    const text=await r.text();
    if(!r.ok){prDiffText=null;el.innerHTML=`<span class="dl dl-del">${esc(text)}</span>`;return}
    paintPRDiff(text);
  }catch(e){
    el.innerHTML='<span class="dl dl-del">Error de conexión.</span>';
  }
}

async function loadPRComments(){
  const dir=cwd();
  const el=document.getElementById('rv-comments-list');
  el.innerHTML='<div class="empty">Cargando&#8230;</div>';

  try{
    const r=await fetch('/api/review/pr/comments'+q+'&cwd='+encodeURIComponent(dir)+'&pr='+currentPR);
    if(!r.ok){el.innerHTML='<div class="empty err-msg">'+esc(await r.text())+'</div>';return}
    const data=await r.json();

    const all=[];
    for(const c of data.comments||[])all.push({...c,kind:'comment'});
    for(const r of data.reviews||[]){
      const hasContent=r.body||r.state;
      if(!hasContent)continue;
      all.push({...r,kind:'review'});
    }
    const at=c=>c.created_at||c.submitted_at||'';
    all.sort((a,b)=>new Date(at(a))-new Date(at(b)));

    if(!all.length){el.innerHTML='<div class="empty">Sin comentarios aún.</div>';return}

    let html='';
    for(const c of all){
      const author=c.user?.login||'unknown';
      const date=at(c)?fmtDate(at(c)):'';
      const isSubmittedReview=c.kind==='review' && c.state && c.state!=='PENDING';
      const stateTag=isSubmittedReview
        ? `<span class="comment-state state-${c.state}">${esc(c.state.replace('_',' '))}</span>` : '';
      html+=`<div class="comment-item">
        <div class="comment-header">
          <span class="comment-author">@${esc(author)}</span>
          <span class="comment-date">${esc(date)}</span>
          ${stateTag}
        </div>
        <div class="comment-body-text">${esc(c.body||'')}</div>
      </div>`;
    }
    el.innerHTML=html;
  }catch(e){el.innerHTML='<div class="empty err-msg">Error de conexión.</div>'}
}

async function submitComment(){
  const dir=cwd();
  const textarea=document.getElementById('rv-comment-text');
  const btn=document.getElementById('rv-comment-submit');
  const body=textarea.value.trim();
  if(!body)return;

  btn.disabled=true;btn.textContent='Enviando&#8230;';
  try{
    const r=await fetch('/api/review/pr/comment'+q+'&cwd='+encodeURIComponent(dir)+'&pr='+currentPR,{
      method:'POST',
      headers:{'content-type':'application/json'},
      body:JSON.stringify({body}),
    });
    if(r.ok){
      textarea.value='';
      loadPRComments();
    }
  }finally{
    btn.disabled=false;btn.textContent='Comentar';
  }
}

async function submitReview(){
  const dir=cwd();
  const event=[...document.querySelectorAll('input[name=rv-event]')].find(r=>r.checked)?.value||'COMMENT';
  const body=document.getElementById('rv-submit-body').value.trim();
  const btn=document.getElementById('rv-submit-btn');

  btn.disabled=true;btn.textContent='Enviando&#8230;';
  try{
    const r=await fetch('/api/review/pr/submit'+q+'&cwd='+encodeURIComponent(dir)+'&pr='+currentPR,{
      method:'POST',
      headers:{'content-type':'application/json'},
      body:JSON.stringify({event,body:body||undefined}),
    });
    if(r.ok){
      document.getElementById('rv-submit-body').value='';
      closePRView();
    }
  }finally{
    btn.disabled=false;btn.textContent='Enviar revisión';
  }
}
