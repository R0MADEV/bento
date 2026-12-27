// Asking about a finished review: the follow-up chat.
let askSse=null;

function showChat(){
  const chat=document.getElementById('rv-chat');
  if(chat)chat.style.display='flex';
}

function hideChat(){
  const chat=document.getElementById('rv-chat');
  if(chat)chat.style.display='none';
  const msgs=document.getElementById('rv-chat-msgs');
  if(msgs)msgs.innerHTML='';
}

function onAskKey(e){
  if(e.key==='Enter'&&!e.shiftKey){e.preventDefault();sendAsk();}
}

function sendAsk(){
  const input=document.getElementById('rv-ask-input');
  const question=(input.value||'').trim();
  if(!question)return;
  if(askSse){askSse.close();askSse=null;}

  const dir=cwd();
  const base=(document.getElementById('rv-base').value||'').trim();
  // None picked: the daemon chooses (`bento_review::agents::or_default`).
  const agent=document.getElementById('rv-agent')?.value||'';

  const msgs=document.getElementById('rv-chat-msgs');
  const qEl=document.createElement('div');
  qEl.className='rv-chat-q';
  qEl.textContent=question;
  msgs.append(qEl);
  input.value='';
  input.style.height='';

  const aEl=document.createElement('div');
  aEl.className='rv-chat-a streaming';
  msgs.append(aEl);
  msgs.scrollTop=msgs.scrollHeight;

  const sendBtn=document.getElementById('rv-ask-send');
  sendBtn.disabled=true;

  let buf='';
  // The review on screen, by its run: the daemon files the answer under it.
  // With none, the checked-out branch's newest, which is what this page reviews.
  const url='/api/review/ask'+q+'&cwd='+encodeURIComponent(dir)+(reviewRunId?'&run_id='+encodeURIComponent(reviewRunId):'')
    +'&agent='+encodeURIComponent(agent)+'&question='+encodeURIComponent(question);
  askSse=new EventSource(url);
  askSse.onmessage=e=>{
    let data;try{data=JSON.parse(e.data);}catch(_){data=e.data;}
    if(data==='[DONE]'){
      askSse.close();askSse=null;
      aEl.classList.remove('streaming');
      sendBtn.disabled=false;
      return;
    }
    buf+=data;
    paintPinnedSoon(msgs,()=>{aEl.innerHTML=mdToHtml(buf);});
  };
  askSse.onerror=()=>{
    askSse.close();askSse=null;
    aEl.classList.remove('streaming');
    if(!buf)aEl.textContent='Error al conectar con el agente.';
    sendBtn.disabled=false;
  };
}
