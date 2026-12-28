// "Rama o PR a revisar…": the project's open PRs first, by number and
// title, then its other branches, suggested as one types, as on the desktop.
// Picking one fills the branch the review is launched on (`review-runs.js`).

function targetOptionsHtml(branches,prs){
  const options=[];
  const heads=new Set();
  for(const pr of prs){
    const head=pr.headRefName||'';
    if(!head)continue;
    heads.add(head);
    options.push('<option value="'+esc(head)+'" label="'+esc('#'+pr.number+' '+pr.title)+'"></option>');
  }
  for(const branch of branches){
    if(heads.has(branch))continue;
    options.push('<option value="'+esc(branch)+'"></option>');
  }
  return options.join('');
}

async function listOf(url){
  try{
    const res=await fetch(url);
    if(!res.ok)return [];
    return await res.json();
  }catch(_){return []}
}

// The suggestions for project `dir`, read again when the project changes.
async function loadTargets(dir){
  const path=encodeURIComponent(dir);
  const [branches,prs]=await Promise.all([
    listOf('/api/review/branches'+q+'&cwd='+path),
    listOf('/api/review/prs'+q+'&cwd='+path),
  ]);
  const list=document.getElementById('rv-targets-datalist');
  if(list)list.innerHTML=targetOptionsHtml(branches,prs);
}
