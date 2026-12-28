// The daemon's reviews (`/api/review/runs*`): launching one, the list of
// every project's (grouped as the core groups them, like the tasks),
// following one from its first line, stopping it, launching it
// again. A review is the daemon's, not this page's: closing the page or
// picking another row only stops following it. One is done by agents in
// terminals of the branch's task: launching it opens its terminal, where
// it goes on as a conversation.
let reviewRuns=[];
let reviewGroups=[];
const foldedRunGroups=new Set();
let selectedRunId=null;
let reviewTimer=null;
let runsTurn=0;
const RUNS_EVERY_MS=2000;

const LIVE_STATES=['queued','running'];
const ENDED_LABEL={done:'terminada',failed:'fallida',cancelled:'cancelada',interrupted:'interrumpida'};

function isLiveRun(run){return LIVE_STATES.includes(run.state)}

function runTitle(run){return run.branch||'cambios actuales'}

// Where it is, as the core says it: its stage and agent while it runs.
function runStateLabel(run){
  if(run.state==='queued')return 'en cola';
  if(run.state!=='running')return ENDED_LABEL[run.state]||run.state;
  if(run.synthesis)return 'verificando';
  if(!run.stage)return 'analizando';
  return run.stage.index+'/'+run.stage.total+' · '+agentLabel(run.stage.agent);
}

// What it can still do: a live one can be stopped; an ended one taken off
// the list, and launched again unless it finished well.
function runActions(run){
  if(isLiveRun(run))return['stop'];
  if(run.state==='done')return['dismiss'];
  return['relaunch','dismiss'];
}

const ACTION_BUTTON={
  stop:'<button class="rv-run-act" onclick="event.stopPropagation();cancelRun(ID)">Detener</button>',
  relaunch:'<button class="rv-run-act" onclick="event.stopPropagation();relaunchRun(ID)">Relanzar</button>',
  dismiss:'<button class="rv-run-act" onclick="event.stopPropagation();dismissRun(ID)">Quitar</button>',
};

// Its agents' terminals, each one a button when there are several.
function terminalButtons(run){
  const terminals=run.terminals||[];
  if(terminals.length<2)return '';
  const id=esc(JSON.stringify(run.id));
  return terminals.map((terminal,index)=>'<button class="rv-run-act rv-run-term" onclick="event.stopPropagation();openReviewTerminal('
    +esc(JSON.stringify(terminal))+','+id+')">Terminal '+(index+1)+'</button>').join('');
}

// A review in terminals whose agent is still there (running, or waiting on
// the person once done) opens there, its report on top; any other shows
// its report here.
function tapRun(id){
  const run=reviewRuns.find(r=>r.id===id);
  const terminals=(run&&run.terminals)||[];
  const hasItsAgent=Boolean(run)&&(isLiveRun(run)||Boolean(run.activity));
  if(hasItsAgent&&terminals.length>0){openReviewTerminal(terminals[0],id);return}
  followRun(id);
}

// As the desktop sums them up: finished of all, and those running.
function runsSummary(runs){
  let done=0,live=0;
  for(const run of runs){
    if(run.state==='done')done++;
    if(isLiveRun(run))live++;
  }
  return 'Terminadas '+done+'/'+runs.length+' · En curso '+live;
}

// What its agent's terminal is doing, as the core reads it.
const ACTIVITY_LABEL={working:'trabajando',waiting:'esperándote'};

// The folder it is done in: its task's name, as Tasks shows it.
function runFolder(run){
  if(!run.task)return '';
  return run.task.split('/').filter(Boolean).pop()||'';
}

function runRow(run){
  const id=esc(JSON.stringify(run.id));
  const agents=run.agents.split(',').filter(Boolean).map(agentLabel).join(' + ');
  const actions=terminalButtons(run)+runActions(run).map(action=>ACTION_BUTTON[action].replace('ID',id)).join('');
  const active=run.id===selectedRunId?' active':'';
  const error=run.error?'<span class="rv-run-error">'+esc(run.error)+'</span>':'';
  const activity=ACTIVITY_LABEL[run.activity]?'<span class="rv-run-activity activity-'+esc(run.activity)+'">'+ACTIVITY_LABEL[run.activity]+'</span>':'';
  const folder=runFolder(run)?'<span class="rv-run-folder">'+esc(runFolder(run))+'</span>':'';
  return '<div class="rv-run'+active+'" onclick="tapRun('+id+')">'
    +'<div class="rv-run-info"><span class="rv-run-title">'+esc(runTitle(run))+'</span>'
    +'<span class="rv-run-meta">'+esc(agents)+activity+'</span>'+folder+error+'</div>'
    +'<span class="rv-run-state state-'+esc(run.state)+'">'+esc(runStateLabel(run))+'</span>'
    +'<div class="rv-run-acts">'+actions+'</div></div>';
}

// A project's head, folding its reviews away as Tasks folds a project.
function groupHead(group){
  const folded=foldedRunGroups.has(group.project);
  const project=esc(JSON.stringify(group.project));
  return '<div class="rv-group'+(folded?' collapsed':'')+'" onclick="toggleRunGroup('+project+')">'
    +'<span class="rv-group-caret">'+(folded?'▸':'▾')+'</span>'
    +'<span class="rv-group-name">'+esc(group.name)+'</span>'
    +'<span class="rv-group-count">'+group.rows.length+'</span></div>';
}

function groupHtml(group){
  if(foldedRunGroups.has(group.project))return groupHead(group);
  return groupHead(group)+group.rows.map(runRow).join('');
}

function renderRuns(){
  const list=document.getElementById('rv-runs');
  if(!list)return;
  list.style.display=reviewGroups.length?'flex':'none';
  list.innerHTML=reviewGroups.map(groupHtml).join('');
  const summary=document.getElementById('rv-summary');
  if(summary)summary.textContent=runsSummary(reviewRuns);
  const selected=reviewRuns.find(run=>run.id===selectedRunId);
  document.getElementById('rv-stop').style.display=selected&&isLiveRun(selected)?'block':'none';
}

// The daemon's reviews by project; the rows, flat, for finding one by id.
function showGroups(groups){
  reviewGroups=groups;
  reviewRuns=[];
  for(const group of groups){
    reviewRuns.push(...group.rows);
  }
  renderRuns();
}

function toggleRunGroup(project){
  if(foldedRunGroups.has(project))foldedRunGroups.delete(project);
  else foldedRunGroups.add(project);
  renderRuns();
}

function isReviewOnView(){
  const page=document.getElementById('page-review');
  return Boolean(page)&&page.style.display!=='none'&&!document.hidden;
}

// Every project's reviews, from the daemon. Only while they are seen:
// nobody reads them otherwise.
async function pollRuns(){
  if(!isReviewOnView())return;
  const turn=++runsTurn;
  try{
    const res=await fetch('/api/review/runs/groups'+q);
    if(!res.ok||turn!==runsTurn)return;
    showGroups(await res.json());
  }catch(_){}
}

// From the review tab: entering it starts asking, leaving it stops.
let runsPoll=null;
function watchRuns(on){
  if(runsPoll){clearInterval(runsPoll);runsPoll=null;}
  if(!on)return;
  void pollRuns();
  runsPoll=setInterval(pollRuns,RUNS_EVERY_MS);
}

function toggleProgressStream(){
  const s=document.getElementById('rv-progress-stream');
  const t=document.getElementById('rv-progress-toggle');
  const collapsed=s.classList.toggle('collapsed');
  t.textContent=collapsed?'▶':'▼';
}

// Another project: none followed yet. The list is every project's already.
function forgetRuns(){
  stopFollowing();
  selectedRunId=null;
  renderRuns();
  void pollRuns();
}

// Leaves the review it follows alone: it goes on in the daemon.
function stopFollowing(){
  if(reviewSse){reviewSse.close();reviewSse=null;}
  if(reviewTimer){clearInterval(reviewTimer);reviewTimer=null;}
  document.getElementById('rv-progress').style.display='none';
}

async function runCommand(action,id){
  try{await fetch('/api/review/runs/'+action+q+'&run_id='+encodeURIComponent(id),{method:'POST'});}catch(_){}
  await pollRuns();
}

function cancelRun(id){return runCommand('cancel',id)}
function dismissRun(id){
  if(id===selectedRunId){stopFollowing();selectedRunId=null;}
  return runCommand('dismiss',id);
}

// The followed one, from the Stop button.
async function stopReview(){
  if(selectedRunId)await cancelRun(selectedRunId);
}

// Opens a review's terminal (`terminal.js`), its report above it
// (`review-report.js`), coming back to the reviews.
function openReviewTerminal(id,runId){
  backToReview=true;
  document.getElementById('page-review').style.display='none';
  watchRuns(false);
  attach(id,'Review');
  if(runId)showReviewReport(runId);
}

// What the daemon answered: the review, and for one in terminals where it
// is or why it could not start.
async function launched(res){
  if(!res.ok)return;
  const started=await res.json();
  if(started.error){
    const out=document.getElementById('rv-output');
    out.className='rv-md';
    out.innerHTML='<p class="err-msg">'+esc(started.error)+'</p>';
    await pollRuns();
    return;
  }
  followRun(started.run_id);
  await pollRuns();
  const terminals=started.terminals||[];
  if(terminals.length)openReviewTerminal(terminals[0],started.run_id);
}

async function relaunchRun(id){
  try{await launched(await fetch('/api/review/runs/relaunch'+q+'&run_id='+encodeURIComponent(id),{method:'POST'}));}catch(_){}
}

// Launches a review on the daemon, which answers with its run: a new one,
// or the same review already on its way. Either is the one followed.
async function startReview(){
  const dir=cwd();
  if(!dir)return;
  const base=document.getElementById('rv-base').value.trim();
  const branch=(document.getElementById('rv-branch').value||'').trim();
  let url='/api/review/runs/start'+q+'&cwd='+encodeURIComponent(dir)+'&base='+encodeURIComponent(base)+'&agents='+encodeURIComponent(selectedAgents().join(','))+'&terminal=true';
  if(branch)url+='&branch='+encodeURIComponent(branch);
  url+=contextParam();
  try{await launched(await fetch(url,{method:'POST'}));}
  catch(_){document.getElementById('rv-output').innerHTML='<p class="err-msg">Error de conexión.</p>';}
}

// What the screen shows while a review is followed, from its first line.
function resetFollowView(){
  const out=document.getElementById('rv-output');
  hideChat();
  reviewSessionId=null;reviewSessionAgent=null;
  out.className='empty-state';
  out.innerHTML='<div class="rv-placeholder">Esperando síntesis&#8230;</div>';
  document.getElementById('rv-progress-status').textContent='Iniciando…';
  document.getElementById('rv-progress-meta').textContent='';
  const stream=document.getElementById('rv-progress-stream');
  stream.textContent='';
  stream.classList.remove('collapsed');
  document.getElementById('rv-progress-toggle').textContent='▼';
  document.getElementById('rv-progress').style.display='block';
}

// How long it has run, from the daemon's own start.
function tickElapsed(id){
  const run=reviewRuns.find(r=>r.id===id);
  if(!run)return;
  const end=run.ended_at||Date.now();
  document.getElementById('rv-progress-meta').textContent=Math.max(0,Math.floor((end-run.started_at)/1000))+'s';
}

// Each line arrives already typed by the daemon (`bento_review::stream::StreamLine`,
// {kind, value}): here it is only painted, without re-reading the [MARKERS].
function followRun(id){
  stopFollowing();
  selectedRunId=id;
  reviewRunId=id;
  resetFollowView();
  renderRuns();
  const out=document.getElementById('rv-output');
  const progress=document.getElementById('rv-progress');
  const progressStatus=document.getElementById('rv-progress-status');
  const progressStream=document.getElementById('rv-progress-stream');
  let finalBuf='',batchBuf='',hasSynthesis=false,hasDocument=false;
  const agentReports=[];
  reviewTimer=setInterval(()=>tickElapsed(id),500);
  const source=new EventSource('/api/review/runs/follow'+q+'&run_id='+encodeURIComponent(id));
  reviewSse=source;
  const keepBatch=()=>{if(batchBuf.trim())agentReports.push(batchBuf);batchBuf='';};
  const paintFinal=()=>{out.className='rv-md';out.innerHTML=mdToHtml(finalBuf);};
  // The engine says who runs each stage, as the list does.
  const stageLabel=({index,total,agent})=>agentLabel(agent)+' · '+index+'/'+total;
  const end=()=>{
    source.close();
    if(reviewSse===source)reviewSse=null;
    if(reviewTimer){clearInterval(reviewTimer);reviewTimer=null;}
    progress.style.display='none';
  };
  const onEvent={
    document:value=>{finalBuf=value;hasDocument=true;paintFinal();},
    // The followed review ended (finished, stopped or failed): the list says which.
    done:()=>{
      keepBatch();
      if(!hasSynthesis&&!hasDocument&&agentReports.length){finalBuf=agentReports[agentReports.length-1];paintFinal();}
      if(finalBuf)showChat();
      end();
      void pollRuns();
    },
    error:value=>{out.className='rv-md';out.innerHTML='<p class="err-msg">'+esc(value)+'</p>';},
    run:value=>{reviewRunId=value;},
    session:({agent,id:session})=>{reviewSessionAgent=agent;reviewSessionId=session;},
    tool:value=>{progressStatus.textContent=value.slice(0,120);},
    batch:value=>{
      keepBatch();
      progressStatus.textContent=stageLabel(value);
      progressStream.textContent='';
    },
    synthesis:()=>{
      keepBatch();
      hasSynthesis=true;
      progressStatus.textContent='Síntesis final…';
      out.className='rv-md';
      out.innerHTML='';
    },
    text:value=>{
      if(hasSynthesis){finalBuf+=value;paintPinnedSoon(out,paintFinal);return}
      batchBuf+=value;
      paintPinnedSoon(progressStream,()=>{progressStream.textContent=batchBuf;});
    },
  };
  source.onmessage=e=>{
    if(reviewSse!==source)return;
    let event;try{event=JSON.parse(e.data);}catch(_){return}
    const handle=event&&onEvent[event.kind];
    if(handle)handle(event.value);
  };
  // A lost connection only loses the following: the review goes on, and
  // picking its row again hears it from the start.
  source.onerror=()=>{
    if(reviewSse!==source)return;
    if(!finalBuf&&!batchBuf)out.innerHTML='<p class="err-msg">Se perdió la conexión con la review. Tócala en la lista para seguirla.</p>';
    end();
  };
}
