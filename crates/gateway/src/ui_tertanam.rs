//! Control UI tertanam: satu halaman HTML mandiri di dalam binary,
//! disajikan gateway bila direktori UI eksternal tidak ditemukan.
//! Chat memakai POST /chat; status memakai GET /status.

pub const HTML: &str = r##"<!doctype html>
<html lang="id"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>MonClaw</title>
<style>
:root{color-scheme:dark;--bg:#14161a;--panel:#1d2026;--line:#2e333d;--text:#f2ead9;--muted:#a49f92;--accent:#f6c453}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--text);font:15px/1.55 system-ui,sans-serif}
header{display:flex;gap:12px;align-items:center;padding:14px 20px;border-bottom:1px solid var(--line)}
h1{font-size:19px;margin:0}h1 span{color:var(--accent)}
#status{color:var(--muted);font-size:13px;margin-left:auto;text-align:right}
main{max-width:860px;margin:0 auto;padding:20px 16px 130px}
.msg{padding:10px 14px;border-radius:12px;margin:10px 0;white-space:pre-wrap;word-break:break-word}
.user{background:#2b2f36;margin-left:15%}.bot{background:var(--panel);border:1px solid var(--line);margin-right:8%}
.err{border-color:#8a3b3b;color:#ffb4a2}
form{position:fixed;left:0;right:0;bottom:0;background:var(--bg);border-top:1px solid var(--line);padding:12px}
.row{max-width:860px;margin:0 auto;display:flex;gap:8px}
textarea{flex:1;background:var(--panel);color:var(--text);border:1px solid var(--line);border-radius:10px;padding:11px;resize:none;font:inherit}
button{background:var(--accent);border:0;border-radius:10px;padding:0 20px;font:inherit;font-weight:600;cursor:pointer}
button:disabled{opacity:.5}.bar{max-width:860px;margin:0 auto 8px;display:flex;gap:8px}
.bar input{background:var(--panel);color:var(--text);border:1px solid var(--line);border-radius:8px;padding:6px 10px;font:inherit;font-size:13px}
</style></head><body>
<header><h1>🦀 <span>MonClaw</span></h1><div id="status">memuat status…</div></header>
<main id="chat"><div class="msg bot">Halo! Kirim pesan untuk mulai.</div></main>
<form id="f"><div class="bar">
<input id="session" value="utama" title="Sesi" size="14">
<input id="token" type="password" placeholder="Token gateway (bila diatur)" size="28">
</div><div class="row">
<textarea id="input" rows="2" placeholder="Tulis pesan… (Enter kirim, Shift+Enter baris baru)"></textarea>
<button id="send">Kirim</button></div></form>
<script>
const $=id=>document.getElementById(id),chat=$('chat');
$('token').value=localStorage.getItem('monclaw-token')||'';
const headers=()=>{const t=$('token').value.trim();localStorage.setItem('monclaw-token',t);
 return t?{'Content-Type':'application/json','Authorization':'Bearer '+t}:{'Content-Type':'application/json'}};
fetch('/status').then(r=>r.json()).then(s=>{
 $('status').textContent='v'+s.version+' · '+s.model+' · UI '+(s.uiDir||'tertanam');
}).catch(()=>{$('status').textContent='gateway tidak terjangkau'});
function add(text,cls){const d=document.createElement('div');d.className='msg '+cls;d.textContent=text;
 chat.appendChild(d);window.scrollTo(0,document.body.scrollHeight);return d}
$('input').addEventListener('keydown',e=>{if(e.key==='Enter'&&!e.shiftKey){e.preventDefault();$('f').requestSubmit()}});
$('f').addEventListener('submit',async e=>{e.preventDefault();
 const text=$('input').value.trim();if(!text)return;$('input').value='';add(text,'user');
 $('send').disabled=true;const wait=add('MonClaw berpikir…','bot');
 try{const r=await fetch('/chat',{method:'POST',headers:headers(),
   body:JSON.stringify({message:text,session:$('session').value.trim()||'utama'})});
  const d=await r.json().catch(()=>({}));
  if(!r.ok)throw new Error(d.error||('HTTP '+r.status));
  wait.textContent=d.reply||'(jawaban kosong)';
 }catch(err){wait.textContent='Galat: '+err.message;wait.classList.add('err')}
 $('send').disabled=false;$('input').focus()});
</script></body></html>"##;
