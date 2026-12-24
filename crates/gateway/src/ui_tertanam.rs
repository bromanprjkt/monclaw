//! Control UI tertanam: satu halaman HTML mandiri di dalam binary,
//! disajikan gateway bila direktori UI eksternal tidak ditemukan.
//! Tampilan mengikuti Control UI OpenClaw (sidebar, palet gelap aksen
//! merah, composer kartu). Chat streaming via POST /chat/stream (SSE),
//! status via GET /status.

pub const HTML: &str = r##"<!doctype html>
<html lang="id"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>MonClaw</title>
<style>
:root{color-scheme:dark;--bg:#0e1015;--bg-accent:#13151b;--elevated:#191c24;--hover:#1f2330;
--card:#161920;--text:#bcbcc0;--strong:#f4f4f5;--muted:#8b8b94;--border:#1e2028;--border2:#2e3040;
--accent:#ff5c5c;--accent-hover:#ff7070;--accent-subtle:rgba(255,92,92,.1)}
*{box-sizing:border-box}html,body{height:100%}body{margin:0;background:var(--bg);color:var(--text);
font:14.5px/1.6 -apple-system,BlinkMacSystemFont,"Segoe UI",Inter,system-ui,sans-serif;display:flex}
a{color:var(--accent-hover)}
/* sidebar */
aside{width:248px;flex:0 0 248px;background:var(--bg-accent);border-right:1px solid var(--border);
display:flex;flex-direction:column;padding:14px 10px;gap:2px}
.logo{display:flex;align-items:center;gap:10px;padding:4px 8px 16px;color:var(--strong);
font-weight:650;font-size:16px;letter-spacing:-.01em}
.logo .claw{width:30px;height:30px;border-radius:9px;background:linear-gradient(145deg,#ff6d5a,#c2372b);
display:grid;place-items:center;font-size:17px;box-shadow:0 4px 14px rgba(255,92,92,.25)}
.logo small{display:block;color:var(--muted);font-weight:400;font-size:11.5px}
.navlabel{color:var(--muted);font-size:11px;font-weight:600;text-transform:uppercase;letter-spacing:.08em;padding:14px 8px 5px}
.nav{display:flex;align-items:center;gap:9px;padding:7px 8px;border-radius:8px;color:var(--text);
cursor:pointer;border:0;background:none;font:inherit;text-align:left;width:100%}
.nav:hover{background:var(--hover);color:var(--strong)}
.nav.active{background:rgba(255,255,255,.07);color:var(--strong)}
.nav .ic{width:16px;text-align:center;opacity:.75;font-size:13px}
.sidefoot{margin-top:auto;border-top:1px solid var(--border);padding:12px 8px 2px;font-size:12.5px;color:var(--muted)}
.dot{display:inline-block;width:8px;height:8px;border-radius:50%;background:#3fb68b;margin-right:7px}
.dot.off{background:var(--accent)}
.sidefoot input{width:100%;margin-top:9px;background:var(--card);color:var(--text);
border:1px solid var(--border);border-radius:8px;padding:7px 9px;font:inherit;font-size:12.5px}
.sidefoot input:focus{outline:none;border-color:var(--border2)}
/* main */
main{flex:1;display:flex;flex-direction:column;min-width:0}
header{height:52px;flex:0 0 52px;display:flex;align-items:center;gap:12px;padding:0 20px;
border-bottom:1px solid var(--border);background:rgba(14,16,21,.96)}
header .title{color:var(--strong);font-weight:600}
header .sub{color:var(--muted);font-size:12.5px}
header .spacer{flex:1}
.chip{border:1px solid var(--border);background:var(--card);border-radius:999px;
padding:3px 11px;font-size:12px;color:var(--muted)}
.chip b{color:var(--text);font-weight:550}
#scroll{flex:1;overflow-y:auto}
#chat{max-width:800px;margin:0 auto;padding:28px 24px 24px}
.empty{text-align:center;padding:12vh 0 0;color:var(--muted)}
.empty .claw{font-size:44px}
.empty h2{color:var(--strong);font-weight:650;margin:10px 0 4px;font-size:21px}
.msg{margin:0 0 22px;animation:in .18s ease}@keyframes in{from{opacity:0;transform:translateY(4px)}}
.msg .who{font-size:12px;font-weight:600;color:var(--muted);margin-bottom:4px;display:flex;gap:7px;align-items:center}
.msg .who .av{width:20px;height:20px;border-radius:6px;display:grid;place-items:center;font-size:11px;
background:linear-gradient(145deg,#ff6d5a,#c2372b)}
.msg.user{display:flex;flex-direction:column;align-items:flex-end}
.msg.user .body{background:var(--elevated);border:1px solid var(--border);border-radius:16px 16px 4px 16px;
padding:9px 14px;max-width:82%;color:var(--strong);white-space:pre-wrap;word-break:break-word}
.msg.bot .body{color:var(--text);word-break:break-word}
.msg.bot .body p{margin:0 0 10px}.msg.bot .body p:last-child{margin-bottom:0}
.msg code{background:var(--elevated);border:1px solid var(--border);border-radius:5px;padding:1px 5px;
font:12.5px ui-monospace,SFMono-Regular,Menlo,monospace;color:var(--strong)}
.msg pre{background:var(--card);border:1px solid var(--border);border-radius:10px;padding:12px 14px;overflow-x:auto}
.msg pre code{background:none;border:0;padding:0}
.msg ul{margin:4px 0 10px;padding-left:22px}
.msg.err .body{color:#ffb4a2}
.typing{display:inline-flex;gap:4px;padding:6px 0}.typing i{width:7px;height:7px;border-radius:50%;
background:var(--muted);animation:b 1.2s infinite}.typing i:nth-child(2){animation-delay:.15s}
.typing i:nth-child(3){animation-delay:.3s}@keyframes b{0%,60%,100%{opacity:.3}30%{opacity:1}}
/* composer */
.composerwrap{flex:0 0 auto;padding:8px 24px 20px}
.composer{max-width:800px;margin:0 auto;background:var(--elevated);border:1px solid var(--border2);
border-radius:18px;padding:10px 10px 8px;box-shadow:0 10px 34px rgba(0,0,0,.35);transition:border-color .15s,box-shadow .15s}
.composer:focus-within{border-color:rgba(255,92,92,.55);box-shadow:0 0 0 3px var(--accent-subtle),0 10px 34px rgba(0,0,0,.35)}
.composer textarea{width:100%;background:none;border:0;resize:none;color:var(--strong);font:inherit;
padding:4px 6px;max-height:180px}.composer textarea:focus{outline:none}
.composer textarea::placeholder{color:var(--muted)}
.composer .row{display:flex;align-items:center;gap:8px}
.composer .row .hint{color:var(--muted);font-size:12px;margin-right:auto;padding-left:6px}
.composer select{background:var(--card);color:var(--muted);border:1px solid var(--border);
border-radius:999px;padding:4px 9px;font:inherit;font-size:12px}
#send{width:34px;height:34px;border-radius:50%;border:0;background:var(--accent);color:#0e1015;
font-size:16px;font-weight:700;cursor:pointer;display:grid;place-items:center}
#send:hover{background:var(--accent-hover)}#send:disabled{opacity:.4;cursor:default}
@media(max-width:760px){aside{display:none}#chat{padding:20px 16px}.composerwrap{padding:8px 12px 14px}}
</style></head><body>
<aside>
 <div class="logo"><span class="claw">🦀</span><span>MonClaw<small>Control UI</small></span></div>
 <button class="nav active"><span class="ic">💬</span>Chat</button>
 <div class="navlabel">Sesi</div>
 <button class="nav" data-session="utama"><span class="ic">●</span>utama</button>
 <button class="nav" id="newchat"><span class="ic">＋</span>Sesi baru</button>
 <div class="navlabel">Gateway</div>
 <button class="nav" id="navstatus"><span class="ic">◉</span>Status</button>
 <div class="sidefoot">
  <div><span class="dot off" id="dot"></span><span id="conn">menghubungi gateway…</span></div>
  <div id="ver" style="margin-top:5px"></div>
  <input id="token" type="password" placeholder="Token gateway (bila diatur)">
 </div>
</aside>
<main>
 <header><span class="title" id="sessTitle">utama</span><span class="sub">sesi chat</span>
  <span class="spacer"></span><span class="chip" id="modelChip">model <b>…</b></span></header>
 <div id="scroll"><div id="chat">
  <div class="empty" id="empty"><div class="claw">🦀</div><h2>Halo, saya MonClaw</h2>
  <div>Kirim pesan untuk mulai. Enter untuk kirim, Shift+Enter baris baru.</div></div>
 </div></div>
 <div class="composerwrap"><form class="composer" id="f">
  <textarea id="input" rows="2" placeholder="Tulis pesan ke MonClaw…"></textarea>
  <div class="row"><span class="hint">Enter kirim · Shift+Enter baris baru</span>
  <button id="send" title="Kirim">↑</button></div>
 </form></div>
</main>
<script>
const $=id=>document.getElementById(id),chat=$('chat'),scroll=$('scroll');
let session=localStorage.getItem('monclaw-session')||'utama';
$('token').value=localStorage.getItem('monclaw-token')||'';
const headers=()=>{const t=$('token').value.trim();localStorage.setItem('monclaw-token',t);
 return t?{'Content-Type':'application/json','Authorization':'Bearer '+t}:{'Content-Type':'application/json'}};
function setSession(s){session=s;localStorage.setItem('monclaw-session',s);$('sessTitle').textContent=s}
setSession(session);
async function status(){try{const r=await fetch('/status');const s=await r.json();
 $('dot').className='dot';$('conn').textContent='gateway terhubung';
 $('ver').textContent='v'+s.version+' · UI '+(s.uiDir||'tertanam');
 $('modelChip').innerHTML='model <b></b>';$('modelChip').querySelector('b').textContent=s.model||'-';
 return s}catch(e){$('dot').className='dot off';$('conn').textContent='gateway tidak terjangkau';return null}}
status();
$('navstatus').onclick=async()=>{const s=await status();
 add(s?('Gateway v'+s.version+' · model '+s.model+' · UI '+(s.uiDir||'tertanam')):'Gateway tidak terjangkau.','bot',!s)};
$('newchat').onclick=()=>{const s=prompt('Nama sesi baru:','sesi-'+Date.now().toString(36));
 if(s&&s.trim()){setSession(s.trim());chat.innerHTML='';add('Sesi "'+session+'" dimulai.','bot')}};
document.querySelector('[data-session]').onclick=()=>setSession('utama');
const esc=s=>s.replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
function md(src){ // markdown ringan: blok kode, inline code, tebal, miring, daftar, paragraf
 const blocks=[];src=src.replace(/```(\w*)\n?([\s\S]*?)```/g,(m,l,c)=>{blocks.push('<pre><code>'+esc(c.replace(/\n$/,''))+'</code></pre>');return '\u0001'+(blocks.length-1)+'\u0001'});
 let h=esc(src).replace(/`([^`]+)`/g,'<code>$1</code>')
  .replace(/\*\*([^*]+)\*\*/g,'<strong>$1</strong>').replace(/(^|\W)\*([^*\n]+)\*/g,'$1<em>$2</em>');
 h=h.split(/\n{2,}/).map(p=>{const lines=p.split('\n');
   if(lines.every(l=>/^\s*[-*] /.test(l)))return '<ul>'+lines.map(l=>'<li>'+l.replace(/^\s*[-*] /,'')+'</li>').join('')+'</ul>';
   return '<p>'+lines.join('<br>')+'</p>'}).join('');
 return h.replace(/\u0001(\d+)\u0001/g,(m,i)=>blocks[+i])}
function add(text,cls,err){$('empty')?.remove();const d=document.createElement('div');
 d.className='msg '+cls+(err?' err':'');
 if(cls==='bot')d.innerHTML='<div class="who"><span class="av">🦀</span>MonClaw</div><div class="body"></div>';
 else d.innerHTML='<div class="body"></div>';
 const body=d.querySelector('.body');
 if(cls==='bot')body.innerHTML=md(text);else body.textContent=text;
 chat.appendChild(d);scroll.scrollTop=scroll.scrollHeight;return body}
const input=$('input');
input.addEventListener('input',()=>{input.style.height='auto';input.style.height=Math.min(input.scrollHeight,180)+'px'});
input.addEventListener('keydown',e=>{if(e.key==='Enter'&&!e.shiftKey){e.preventDefault();$('f').requestSubmit()}});
$('f').addEventListener('submit',async e=>{e.preventDefault();
 const text=input.value.trim();if(!text)return;input.value='';input.style.height='auto';
 add(text,'user');$('send').disabled=true;
 const body=add('','bot');body.innerHTML='<span class="typing"><i></i><i></i><i></i></span>';
 let acc='';
 try{const r=await fetch('/chat/stream',{method:'POST',headers:headers(),
   body:JSON.stringify({message:text,session})});
  if(!r.ok||!r.body)throw new Error('HTTP '+r.status);
  const rd=r.body.getReader(),dec=new TextDecoder();let buf='';
  for(;;){const{done,value}=await rd.read();if(done)break;buf+=dec.decode(value,{stream:true});
   let i;while((i=buf.indexOf('\n\n'))>=0){const ev=buf.slice(0,i);buf=buf.slice(i+2);
    const data=ev.split('\n').filter(l=>l.startsWith('data:')).map(l=>l.slice(5).trim()).join('');
    if(!data)continue;let d;try{d=JSON.parse(data)}catch(_){continue}
    if(ev.includes('event: delta')&&d.text){acc+=d.text;body.innerHTML=md(acc);scroll.scrollTop=scroll.scrollHeight}
    else if(ev.includes('event: done')){if(d.reply)acc=d.reply}
    else if(ev.includes('event: error'))throw new Error(d.error||'galat gateway')}}
  body.innerHTML=md(acc||'(jawaban kosong)');
 }catch(err){body.parentElement.classList.add('err');body.innerHTML=md('Galat: '+err.message)}
 $('send').disabled=false;input.focus();scroll.scrollTop=scroll.scrollHeight});
input.focus();
</script></body></html>"##;
