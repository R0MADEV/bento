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
  prLineComments=[];prThreads=[];prResolved=new Set();
  // The diff and its conversations at once: the diff is painted as soon as it
  // comes, and each comment goes under its line when they arrive.
  const diff=loadPRDiff();
  const threads=loadPRThreads(number).then(()=>{if(currentPR===number)injectPRComments()});
  await Promise.all([diff,threads]);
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

// For `pr`: answers for a PR left meanwhile are dropped.
async function loadPRThreads(pr){
  const dir=cwd();
  const at=q+'&cwd='+encodeURIComponent(dir)+'&pr='+pr;
  try{
    const [comments,threads,resolved]=await Promise.all([
      fetch('/api/review/pr/line_comments'+at).then(r=>r.ok?r.json():[]),
      fetch('/api/review/pr/threads'+at).then(r=>r.ok?r.json():[]),
      fetch('/api/review/pr/resolved'+at).then(r=>r.ok?r.json():[]),
    ]);
    if(currentPR!==pr)return;
    prLineComments=comments;prThreads=threads;prResolved=new Set(resolved);
  }catch(_){
    if(currentPR!==pr)return;
    prLineComments=[];prThreads=[];prResolved=new Set();
  }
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
  await loadPRThreads(currentPR);injectPRComments();
}

async function toggleResolved(id){
  const dir=cwd();
  try{
    await fetch('/api/review/pr/resolve'+q+'&cwd='+encodeURIComponent(dir)+'&pr='+currentPR,{
      method:'POST',headers:{'content-type':'application/json'},
      body:JSON.stringify({comment_id:id,resolved:!isResolved(id)}),
    });
  }catch(_){}
  await loadPRThreads(currentPR);injectPRComments();
}

// The diff being viewed, as the daemon numbered it (`/api/review/pr/diff_lines`),
// one group of lines or rows per file.
let prDiffFiles=null;
// Each fetch has its turn: one that answers after another was asked (switching
// view, another PR) doesn't paint over it.
let prDiffPaint=0;
// The files painted at once; the rest when asked, or when scrolled near.
const PR_FILES_AT_ONCE=5;

// The file a line or a row of either view is in.
function fileOf(item,split){
  if(!split)return item.file||'';
  const side=item.left||item.right;
  return side?side.file||'':'';
}

function groupByFile(items,split){
  const files=[];
  let current=null;
  for(const item of items){
    const file=fileOf(item,split);
    if(!current||current.file!==file){current={file,items:[]};files.push(current)}
    current.items.push(item);
  }
  return files;
}

// What's commentable is marked here and not when painting the diff, which the
// review and the PR share and only here is there a PR to comment on. Both views
// mark with `data-line` what GitHub allows commenting on (in two columns, the
// right-hand cell, which is the new file's).
function wireCommentable(scope){
  for(const row of scope.querySelectorAll('[data-line]')){
    const anchor={file:row.dataset.file,line:parseInt(row.dataset.line,10)};
    row.classList.add('dl-commentable');
    row.onclick=()=>commentOnLine(anchor);
  }
}

// The conversations under their line, in what is painted of the diff. Called
// again when they arrive or change, without painting the diff again. Their line
// is the daemon's to say (`anchor`, `bento_review::pr::comment_line`).
function injectPRComments(scope){
  const el=scope||document.getElementById('rv-pr-diff-content');
  if(!el)return;
  for(const old of el.querySelectorAll('.pr-line-comment'))old.remove();
  for(const row of el.querySelectorAll('[data-line]')){
    const file=row.dataset.file,line=parseInt(row.dataset.line,10);
    const mine=prLineComments.filter(c=>c.path===file && c.anchor===line);
    if(!mine.length)continue;
    const under=row.closest('.split-row')||row;
    under.insertAdjacentHTML('afterend',mine.map(commentRow).join(''));
  }
}

function showPRFile(index){
  const section=document.querySelector('.pr-file[data-index="'+index+'"]');
  if(!section||!prDiffFiles||section.dataset.painted)return;
  const {files,split}=prDiffFiles;
  const group=files[index];
  section.dataset.painted='1';
  section.innerHTML=split?renderSplitRows(group.items,group.file):renderLines(group.items,group.file);
  wireCommentable(section);
  injectPRComments(section);
}

let prFileWatcher=null;
function watchPRFiles(el){
  if(prFileWatcher)prFileWatcher.disconnect();
  prFileWatcher=null;
  if(typeof IntersectionObserver==='undefined')return;
  prFileWatcher=new IntersectionObserver(entries=>{
    for(const entry of entries){
      if(!entry.isIntersecting)continue;
      prFileWatcher.unobserve(entry.target);
      showPRFile(entry.target.dataset.index);
    }
  },{rootMargin:'800px'});
  for(const section of el.querySelectorAll('.pr-file:not([data-painted])'))prFileWatcher.observe(section);
}

function paintPRDiff(items,split){
  const files=groupByFile(items,split);
  prDiffFiles={files,split};
  const el=document.getElementById('rv-pr-diff-content');
  let html='';
  for(let index=0;index<files.length;index++){
    const label=esc(files[index].file)+' · '+files[index].items.length+' líneas';
    html+=`<div class="pr-file" data-index="${index}"><button class="pr-file-more" data-index="${index}">Mostrar ${label}</button></div>`;
  }
  el.innerHTML=html;
  for(const more of el.querySelectorAll('.pr-file-more'))more.addEventListener('click',()=>showPRFile(more.dataset.index));
  for(let index=0;index<Math.min(PR_FILES_AT_ONCE,files.length);index++)showPRFile(index);
  watchPRFiles(el);
}

async function loadPRDiff(){
  const dir=cwd();
  const pr=currentPR;
  const split=splitView;
  const turn=++prDiffPaint;
  const el=document.getElementById('rv-pr-diff-content');
  el.innerHTML='<span class="dl dl-ctx">Cargando diff&#8230;</span>';
  const view=split?'&view=split':'';
  try{
    const r=await fetch('/api/review/pr/diff_lines'+q+'&cwd='+encodeURIComponent(dir)+'&pr='+pr+view);
    if(!r.ok){
      const error=await r.text();
      if(turn!==prDiffPaint)return;
      prDiffFiles=null;el.innerHTML=`<span class="dl dl-del">${esc(error)}</span>`;
      return;
    }
    const items=await r.json();
    if(turn!==prDiffPaint)return;
    paintPRDiff(items,split);
  }catch(e){
    if(turn!==prDiffPaint)return;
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
