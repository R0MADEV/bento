// Picking agents, the context a review is sent with, and the list of changed
// files. Running and following reviews is `review-runs.js`'s.

// The agent list is served by the daemon at /agents.js, generated from
// `bento_review::agents`: it was written out again here, and three more times in the HTML.
const AGENTS=window.BENTO_AGENTS||[];

const AGENT_TYPES=AGENTS.map(a=>a.id);

function agentLabel(a){const found=AGENTS.find(x=>x.id===a);return found?found.label:a;}

// Fills the three selectors; the optional ones keep their "Ninguno".
function fillAgentSelects(){
  for(const id of ['rv-agent','rv-agent-secondary','rv-agent-tertiary']){
    const select=document.getElementById(id);
    if(!select)continue;
    for(const agent of AGENTS){
      const option=document.createElement('option');
      option.value=agent.id;
      option.textContent=agent.label;
      select.appendChild(option);
    }
  }
}

fillAgentSelects();

function selectedAgents(){
  const primary=document.getElementById('rv-agent').value||AGENT_TYPES[0];
  const toggle=document.getElementById('rv-compare-toggle').checked;
  if(!toggle)return[primary];
  const sec=document.getElementById('rv-agent-secondary').value;
  const ter=document.getElementById('rv-agent-tertiary').value;
  const extras=[sec,ter].filter(v=>AGENT_TYPES.includes(v));
  return[primary,...extras];
}

function normalizeAgentSelects(){
  const primary=document.getElementById('rv-agent').value||AGENT_TYPES[0];
  const sec=document.getElementById('rv-agent-secondary');
  const ter=document.getElementById('rv-agent-tertiary');
  if(!sec.value)sec.value=primary;
  if(!ter.value)ter.value=primary;
}

function syncAgentUi(){
  const toggle=document.getElementById('rv-compare-toggle').checked;
  document.getElementById('rv-agent-secondary-row').classList.toggle('hidden',!toggle);
  document.getElementById('rv-agent-tertiary-row').classList.toggle('hidden',!toggle);
  if(toggle)normalizeAgentSelects();
  localStorage.setItem('bento.review.agent',document.getElementById('rv-agent').value);
  localStorage.setItem('bento.review.compare-agents',toggle?'1':'0');
  const sec=document.getElementById('rv-agent-secondary').value;
  const ter=document.getElementById('rv-agent-tertiary').value;
  if(sec)localStorage.setItem('bento.review.agent.secondary',sec);
  else localStorage.removeItem('bento.review.agent.secondary');
  if(ter)localStorage.setItem('bento.review.agent.tertiary',ter);
  else localStorage.removeItem('bento.review.agent.tertiary');
  const agents=selectedAgents().map(agentLabel);
  const badge=document.getElementById('rv-agent-badge');
  badge.textContent=agents.length===1?'Agente: '+agents[0]:'Agentes: '+agents.join(' + ');
  badge.style.display='block';
}

function initAgentUi(){
  const primary=localStorage.getItem('bento.review.agent')||AGENT_TYPES[0];
  const compare=localStorage.getItem('bento.review.compare-agents')==='1';
  const sec=localStorage.getItem('bento.review.agent.secondary')||'';
  const ter=localStorage.getItem('bento.review.agent.tertiary')||'';
  const agentEl=document.getElementById('rv-agent');
  const compareEl=document.getElementById('rv-compare-toggle');
  const secEl=document.getElementById('rv-agent-secondary');
  const terEl=document.getElementById('rv-agent-tertiary');
  if(agentEl&&AGENT_TYPES.includes(primary))agentEl.value=primary;
  if(compareEl)compareEl.checked=compare;
  if(secEl&&AGENT_TYPES.includes(sec))secEl.value=sec;
  if(terEl&&AGENT_TYPES.includes(ter))terEl.value=ter;
  syncAgentUi();
}

// What was last said about the branch before reviewing it: the daemon keeps it
// (`bento_review::author_context`), whichever client said it. Only what it
// brought is replaced on another branch, never what is typed and not sent yet.
let contextKept='';
let contextKnown=false;
async function loadReviewContext(){
  const box=document.getElementById('rv-context');
  const branchOf=()=>(document.getElementById('rv-branch').value||'').trim();
  const dir=cwd(),branch=branchOf();
  if(box.value===contextKept)box.value='';
  contextKept='';contextKnown=false;
  if(!dir)return;
  try{
    const res=await fetch('/api/review/context'+q+'&cwd='+encodeURIComponent(dir)+(branch?'&branch='+encodeURIComponent(branch):''));
    const isAnotherNow=cwd()!==dir||branchOf()!==branch;
    if(!res.ok||isAnotherNow)return;
    const kept=await res.json();
    if(box.value===contextKept)box.value=kept;
    contextKept=kept;contextKnown=true;
  }catch(_){}
}
// What a review sends: nothing until the kept one has landed, so running
// before it does not empty it.
function contextParam(){
  const context=document.getElementById('rv-context').value.trim();
  if(!context&&!contextKnown)return '';
  contextKept=document.getElementById('rv-context').value;
  return '&context='+encodeURIComponent(context);
}

// The already-reviewed files of the branch being looked at, and the status
// filter. The marks live in the store shared with the desktop and the CLI,
// so marking here and carrying on there is the same thing.
let reviewViewed=[];
// The branch the listed files are of (none: the checked-out one): the marks are its.
let filesBranch='';
let fileFilter='all';
// By folder or the flat list, like the desktop and cli tree.
let fileTree=false;
// The last loaded list: searching and switching filter work on it.
let reviewFiles=[];

function isViewed(path){return reviewViewed.includes(path)}

// What each filter shows and how many it has is decided by the daemon
// (`bento_review::file_filter`), the same rule as the desktop and the cli.
const FILTER_COUNT={all:'all',A:'added',M:'modified',D:'deleted'};
// The status filter and the search box, by the daemon's rule
// (`bento_review::file_filter`): counts over what the search finds.
async function filterFiles(files,filter,search){
  const res=await fetch('/api/review/file_filter'+q,{
    method:'POST',
    headers:{'Content-Type':'application/json'},
    body:JSON.stringify({files:files.map(f=>({status:f.status||'M',path:f.path||''})),filter,search}),
  });
  if(!res.ok)throw new Error('file_filter '+res.status);
  return res.json();
}
let filesTurn=0;

function setFileFilter(filter){
  fileFilter=filter;
  for(const btn of document.querySelectorAll('#rv-files-filter .chip'))
    btn.classList.toggle('active',btn.dataset.filter===filter);
  // Without asking for the list again: it's the same one, only another part is shown.
  renderFiles();
}

// By folder, with the same rule as the cli tree: the folder is everything
// before the last slash, sorted by name, and whatever sits at the
// root gets no header —it would be a blank line.
// The folder tree is built by the daemon (`bento_review::file_tree`), the
// same rule as the desktop and the cli; rows {kind:'dir',name} or
// {kind:'file',index}.
async function treeOf(files){
  const res=await fetch('/api/review/file_tree'+q,{
    method:'POST',
    headers:{'Content-Type':'application/json'},
    body:JSON.stringify({paths:files.map(f=>f.path||'')}),
  });
  if(!res.ok)throw new Error('file_tree '+res.status);
  return res.json();
}

// The name without the folder, which is already in its header.
function leafName(path){const cut=path.lastIndexOf('/');return cut<0?path:path.slice(cut+1)}

function toggleFileTree(){
  fileTree=!fileTree;
  document.getElementById('rv-files-tree')?.classList.toggle('active',fileTree);
  renderFiles();
}

async function renderFiles(){
  const turn=++filesTurn;
  const el=document.getElementById('rv-files-list');
  const base=document.getElementById('rv-files-base').value.trim();
  const search=document.getElementById('rv-files-search')?.value||'';
  // Without an answer from the daemon nothing is filtered: better to see everything than nothing.
  const filtered=await filterFiles(reviewFiles,fileFilter,search).catch(()=>null);
  if(turn!==filesTurn)return;
  // How many of each kind there are, like the desktop: switching chips blindly doesn't
  // tell whether there is nothing in that status or the filter ate the list.
  for(const btn of document.querySelectorAll('#rv-files-filter .chip')){
    const count=filtered?filtered.counts[FILTER_COUNT[btn.dataset.filter]]:'';
    btn.textContent=btn.dataset.label+' '+count;
  }
  document.getElementById('rv-files-count').textContent=
    reviewFiles.filter(f=>isViewed(f.path)).length+'/'+reviewFiles.length;
  if(!reviewFiles.length){el.innerHTML='<div class="empty">Sin cambios respecto a <strong>'+esc(base)+'</strong>.</div>';return}

  const shown=filtered?filtered.shown.map(i=>reviewFiles[i]):reviewFiles;
  if(!shown.length){el.innerHTML='<div class="empty">Ningún fichero con ese estado.</div>';return}
  // Without an answer from the daemon, the flat list shows rather than nothing.
  const tree=fileTree?await treeOf(shown).catch(()=>null):null;
  if(turn!==filesTurn)return;
  const fileRow=f=>{
    const badge=f.status||'M';
    const add=f.added>0?`<span class="stat-add">+${f.added}</span>`:'';
    const del=f.deleted>0?`<span class="stat-del"> -${f.deleted}</span>`:'';
    const path=esc(JSON.stringify(f.path));
    const mark=isViewed(f.path)?'✓':'○';
    const name=tree?leafName(f.path||''):(f.path||'');
    return `<div class="file-item${isViewed(f.path)?' file-viewed':''}${tree?' file-in-tree':''}" onclick="openFileDiff(${path},${esc(JSON.stringify(base))})">
      <span class="file-viewed-mark" onclick="toggleViewed(${path},event)">${mark}</span>
      <span class="file-badge badge-${badge}">${esc(badge)}</span>
      <span class="file-path">${esc(name)}</span>
      <span class="file-stat">${add}${del}</span>
    </div>`;
  };
  const treeRow=row=>{
    if(row.kind==='dir')return `<div class="file-dir">${esc(row.name)}</div>`;
    const file=shown[row.index];
    if(!file)return '';
    return fileRow(file);
  };
  if(!tree){el.innerHTML=shown.map(fileRow).join('');return}
  el.innerHTML=tree.map(treeRow).join('');
}

async function toggleViewed(path,event){
  event.stopPropagation();
  const dir=cwd();
  const base=document.getElementById('rv-files-base').value.trim();
  reviewViewed=isViewed(path)?reviewViewed.filter(p=>p!==path):[...reviewViewed,path];
  try{
    await fetch('/api/review/viewed'+q,{
      method:'PUT',
      headers:{'content-type':'application/json'},
      body:JSON.stringify({cwd:dir,branch:filesBranch||undefined,base:base||undefined,paths:reviewViewed}),
    });
  }catch(_){}
  // The list is already in memory: repaint instead of fetching it again, since
  // reloading wiped the typed search.
  renderFiles();
}

async function loadFiles(){
  const dir=cwd();
  const base=document.getElementById('rv-files-base').value.trim();
  if(!dir)return;

  const el=document.getElementById('rv-files-list');
  el.innerHTML='<div class="empty">Cargando&#8230;</div>';

  // Show branch indicator
  const info=document.getElementById('rv-branch-info');
  const selOpt=[...document.getElementById('rv-project').selectedOptions][0];
  // The branch being reviewed, if there is one: without it the listing is your
  // uncommitted changes, even if you picked a branch to run the review.
  const branch=(document.getElementById('rv-branch').value||'').trim();
  filesBranch=branch;
  document.getElementById('rv-branch-current').textContent=branch||selOpt?.dataset.branch||'HEAD';
  document.getElementById('rv-branch-base').textContent=base;
  info.style.display='flex';

  try{
    const forBranch=branch?'&branch='+encodeURIComponent(branch):'';
    const [filesRes,viewedRes]=await Promise.all([
      fetch('/api/review/files'+q+'&cwd='+encodeURIComponent(dir)+'&base='+encodeURIComponent(base)+forBranch),
      fetch('/api/review/viewed'+q+'&cwd='+encodeURIComponent(dir)+(base?'&base='+encodeURIComponent(base):'')+forBranch),
    ]);
    if(!filesRes.ok){el.innerHTML='<div class="empty err-msg">'+esc(await filesRes.text())+'</div>';info.style.display='none';return}
    reviewFiles=await filesRes.json();
    reviewViewed=viewedRes.ok?await viewedRes.json():[];
    document.getElementById('rv-files-filter').style.display='flex';
    renderFiles();
  }catch(e){el.innerHTML='<div class="empty err-msg">Error de conexión.</div>'}
}

// In one column or two. The review's diff is kept to repaint it without
// asking the daemon for it again.
let splitView=false,openDiff=null;

function toggleSplit(){
  splitView=!splitView;
  for(const id of ['rv-split-toggle','rv-pr-split-toggle']){
    document.getElementById(id)?.classList.toggle('active',splitView);
  }
  if(openDiff)paintDiff(openDiff.text,openDiff.path);
  // The daemon numbers the PR's diff for the view asked: asked again.
  if(prDiffFiles&&currentPR)loadPRDiff();
}

let diffPaint=0;
async function paintDiff(text,path){
  openDiff={text,path};
  const turn=++diffPaint;
  const {html}=await diffHtml(text,path);
  if(turn!==diffPaint)return;
  document.getElementById('rv-diff-content').innerHTML=html;
}

async function openFileDiff(path, base){
  const dir=cwd();
  const overlay=document.getElementById('rv-file-view');
  document.getElementById('rv-file-title').textContent=path;
  document.getElementById('rv-diff-content').innerHTML='<span class="dl dl-ctx">Cargando&#8230;</span>';
  overlay.classList.add('on');

  try{
    const branch=(document.getElementById('rv-branch').value||'').trim();
    const r=await fetch('/api/review/file'+q+'&cwd='+encodeURIComponent(dir)+'&base='+encodeURIComponent(base)
      +'&path='+encodeURIComponent(path)+(branch?'&branch='+encodeURIComponent(branch):''));
    const text=await r.text();
    if(r.ok)paintDiff(text,path);
    else{openDiff=null;document.getElementById('rv-diff-content').innerHTML=`<span class="dl dl-del">${esc(text)}</span>`}
  }catch(e){
    document.getElementById('rv-diff-content').innerHTML='<span class="dl dl-del">Error de conexión.</span>';
  }
}

function closeFileDiff(){
  document.getElementById('rv-file-view').classList.remove('on');
}
