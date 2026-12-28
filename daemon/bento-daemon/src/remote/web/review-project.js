// The project and branch bar of the review screen: the projects Tasks
// lists, the branches of the one picked, and what picking another resets.

// The project picked last, kept in this browser.
const PROJECT_KEY='bento.review.project';

// What was followed for the project being left: a review still streaming
// painted over the new project's report, and its questions went to the old
// run. Only the following stops: the reviews are the daemon's and go on.
function leaveRunningWork(){
  if(reviewSse)stopFollowing();
  if(askSse){askSse.close();askSse=null;}
}

function onProjectChange(){
  const dir=cwd();
  if(!dir) return;
  localStorage.setItem(PROJECT_KEY,dir);
  leaveRunningWork();
  forgetRuns();
  loadBranches(dir);
  void loadTargets(dir);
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

// The projects Tasks lists (those registered in the core), as in every
// client; the one picked last is kept in this browser, and the folder
// browser still opens any other folder.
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
