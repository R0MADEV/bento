// DEC mode 2026 (synchronized output): an agent's TUI brackets each frame in
// ESC[?2026h ... ESC[?2026l so the terminal shows whole frames. xterm 5.3
// ignores it and paints the half-erased ones in between, which flickers. A
// frame is held until it closes, but never more than 150ms counted from when
// it opened (the desktop's `core/terminal/frameBuffer` does the same).
const SYNC_OPEN='\x1b[?2026h';
const SYNC_CLOSE='\x1b[?2026l';
const SYNC_PREFIX='\x1b[?2026';
const OPEN_FRAME_CAP_MS=150;

// The part of `buf` safe to paint now, and the part still waiting: an open
// frame, or a marker cut in half at the end.
function splitAtSyncBoundary(buf){
  const lastOpen=buf.lastIndexOf(SYNC_OPEN);
  const isInsideOpenFrame=lastOpen!==-1&&buf.indexOf(SYNC_CLOSE,lastOpen+SYNC_OPEN.length)===-1;
  if(isInsideOpenFrame)return{flush:buf.slice(0,lastOpen),keep:buf.slice(lastOpen)};
  for(let k=SYNC_PREFIX.length;k>=1;k--){
    if(buf.endsWith(SYNC_PREFIX.slice(0,k)))return{flush:buf.slice(0,buf.length-k),keep:buf.slice(buf.length-k)};
  }
  return{flush:buf,keep:''};
}

function makeFrameBuffer(paint){
  let pending='';
  let cap=null;
  const release=()=>{
    cap=null;
    if(!pending)return;
    const held=pending;
    pending='';
    paint(held);
  };
  return{
    feed(text){
      const split=splitAtSyncBoundary(pending+text);
      pending=split.keep;
      if(split.flush)paint(split.flush);
      if(!pending&&cap){clearTimeout(cap);cap=null}
      if(pending&&!cap)cap=setTimeout(release,OPEN_FRAME_CAP_MS);
    },
    stop(){
      if(cap)clearTimeout(cap);
      cap=null;
      pending='';
    },
  };
}
