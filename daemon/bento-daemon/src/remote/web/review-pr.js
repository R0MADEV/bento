// Pull requests: diff, comments and submitting a review.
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
  // Conversations before the diff: they are painted under their line, so they
  // have to be there when it's painted.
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

// A tap on a commentable line comments on it. The body via `prompt`, like the
// rest of what's typed from the phone.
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

// The PR's conversations: the line comments and which ones are marked
// resolved. They're read under the line they talk about, not in a separate list,
// which is how it's reviewed on the desktop and in the CLI.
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

// Whether a comment's conversation is resolved, according to GitHub: the daemon
// says so (`bento_review::threads::resolved_comment_ids`), as for everyone.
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

// The diff being viewed, to repaint it when switching view without asking
// the daemon for it again.
let prDiffText=null;
// Each paint has its turn: if another one was requested while the rows were arriving
// (switching view, another PR), the late one doesn't overwrite the new one.
let prDiffPaint=0;

// What's commentable is marked here and not when painting the diff, which the
// review and the PR share and only here is there a PR to comment on. Both views mark
// with `data-line` what GitHub allows commenting on (in two columns, the right-hand
// cell, which is the new file's); comments go under their row.
async function paintPRDiff(text){
  prDiffText=text;
  const turn=++prDiffPaint;
  const {html}=await diffHtml(text);
  if(turn!==prDiffPaint)return;
  const el=document.getElementById('rv-pr-diff-content');
  el.innerHTML=html;

  // Their line is the daemon's to say (`anchor`, `bento_review::pr::comment_line`).
  const commentsOf=(file,line)=>prLineComments.filter(c=>c.path===file && c.anchor===line);
  for(const row of el.querySelectorAll('[data-line]')){
    const anchor={file:row.dataset.file,line:parseInt(row.dataset.line,10)};
    row.classList.add('dl-commentable');
    row.onclick=()=>commentOnLine(anchor);
    const mine=commentsOf(anchor.file,anchor.line);
    if(!mine.length)continue;
    const under=row.closest('.split-row')||row;
    under.insertAdjacentHTML('afterend',mine.map(commentRow).join(''));
  }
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
    // What is shown and in what order is decided by the daemon
    // (`bento_review::pr_discussion`), same as for the desktop and the cli.
    const thread=await r.json();
    if(!thread.length){el.innerHTML='<div class="empty">Sin comentarios aún.</div>';return}

    let html='';
    for(const entry of thread){
      const date=entry.time?fmtDate(entry.time):'';
      const stateTag=entry.decision
        ? `<span class="comment-state state-${esc(entry.decision)}">${esc(entry.decision.replace('_',' '))}</span>` : '';
      html+=`<div class="comment-item">
        <div class="comment-header">
          <span class="comment-author">@${esc(entry.author)}</span>
          <span class="comment-date">${esc(date)}</span>
          ${stateTag}
        </div>
        <div class="comment-body-text">${esc(entry.body)}</div>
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
