// The report of a review done in a terminal, above its agent's terminal:
// the agent goes on below, the report it wrote stays on top, as on the
// desktop. The core gives it (`/api/review/runs/follow`) and deletes it
// (`DELETE /api/review/runs/report`); this only paints it.
let reportSse=null;
let reportRunId=null;
const REPORT_FOLD_KEY='bento.review.reportFolded';

function reportPart(name){return document.getElementById('rv-term-report'+name)}

function isReportFolded(){return localStorage.getItem(REPORT_FOLD_KEY)==='1'}

function paintReportFold(){
  const folded=isReportFolded();
  reportPart('-body').style.display=folded?'none':'';
  reportPart('-caret').textContent=folded?'▸':'▾';
}

// Folds or unfolds it; the next one opens the same way.
function toggleReviewReport(){
  localStorage.setItem(REPORT_FOLD_KEY,isReportFolded()?'0':'1');
  paintReportFold();
}

function paintReportText(text){
  const body=reportPart('-body');
  body.className='rv-term-report-note';
  body.textContent=text;
  reportPart('-delete').style.display='none';
}

function paintReport(document_){
  const body=reportPart('-body');
  body.className='rv-md';
  body.innerHTML=mdToHtml(document_);
  reportPart('-delete').style.display='';
}

// Shows review `runId`'s report: while its agent works, that it does; the
// report once it is written; and that there is none if it ended without.
function showReviewReport(runId){
  leaveReviewReport();
  reportRunId=runId;
  reportPart('').style.display='flex';
  paintReportFold();
  paintReportText('El agente hace la review en su terminal; aquí aparecerá el informe cuando lo termine.');
  let hasReport=false;
  const source=new EventSource('/api/review/runs/follow'+q+'&run_id='+encodeURIComponent(runId));
  reportSse=source;
  const end=()=>{source.close();if(reportSse===source)reportSse=null;};
  source.onmessage=e=>{
    if(reportSse!==source)return;
    let event;try{event=JSON.parse(e.data);}catch(_){return}
    if(event.kind==='document'){hasReport=true;paintReport(event.value);return}
    if(event.kind!=='done')return;
    if(!hasReport)paintReportText('Esta review no dejó informe.');
    end();
  };
  source.onerror=()=>{if(reportSse===source)end();};
}

// Back from the terminal: the report is no longer followed nor shown.
function leaveReviewReport(){
  if(reportSse){reportSse.close();reportSse=null;}
  reportRunId=null;
  reportPart('').style.display='none';
}

// Deletes it everywhere the core keeps it, once confirmed: what is left is
// the conversation with the agent below.
async function deleteReviewReport(){
  if(!reportRunId)return;
  if(!confirm('¿Borrar el informe de esta review? Se borra también del historial; la terminal con el agente sigue abierta.'))return;
  try{
    const res=await fetch('/api/review/runs/report'+q+'&run_id='+encodeURIComponent(reportRunId),{method:'DELETE'});
    if(res.ok)paintReportText('Informe borrado.');
  }catch(_){}
}
