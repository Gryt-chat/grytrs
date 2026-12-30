import {spawn} from 'node:child_process'; import fs from 'node:fs'; import http from 'node:http';
const src=fs.readFileSync(process.argv[2],'utf8'), script=src.split('PAGE_SCRIPT: &str = r#"')[1].split('"#;')[0];
const html=`<!doctype html><title>t</title><style>body{margin:0;font:20px sans-serif}p{margin:0;height:40px}</style><p id=a>Hello owls of the city</p><p><a id=l href="/other">A link here</a></p><p><input id=f value="field text" style="width:200px"></p><img id=i src="/i.png" width=60 height=60 style="display:block"><div id=own style="height:40px;background:#eee">own menu</div><div id=stop style="height:40px;background:#ddd">stops it</div><button id=b style="height:40px">Button</button><script>own.oncontextmenu=e=>{e.preventDefault()};stop.addEventListener('contextmenu',e=>e.stopPropagation())</script>`;
const srv=http.createServer((q,r)=>{if(q.url==='/i.png'){r.setHeader('content-type','image/png');r.end(Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==','base64'))}else{r.setHeader('content-type','text/html');r.end(html)}}).listen(8795,'127.0.0.1');
const c=spawn(process.env.EXE,['--headless=new','--no-sandbox','--remote-debugging-port=9555','--user-data-dir='+process.argv[3],'--no-first-run','about:blank'],{stdio:'ignore'});
const wait=ms=>new Promise(r=>setTimeout(r,ms)); let v; for(let i=0;i<40;i++){try{v=await (await fetch('http://127.0.0.1:9555/json/version')).json();break}catch{await wait(250)}}
const ws=new WebSocket(v.webSocketDebuggerUrl); await new Promise(r=>ws.onopen=r); let id=0; const pend={}, said=[], targets=[];
ws.onmessage=m=>{const d=JSON.parse(m.data); if(d.id){pend[d.id]?.(d);delete pend[d.id]} else if(d.method==='Runtime.bindingCalled')said.push(d.params.name+' '+d.params.payload); else if(d.method==='Target.targetCreated'&&d.params.targetInfo.type==='page')targets.push(d.params.targetInfo.url)};
const send=(method,params={},sessionId)=>new Promise(r=>{pend[++id]=r;ws.send(JSON.stringify({id,method,params,sessionId}))});
await send('Target.setDiscoverTargets',{discover:true}); const {result:{targetId}}=await send('Target.createTarget',{url:'about:blank'}); const {result:{sessionId:s}}=await send('Target.attachToTarget',{targetId,flatten:true});
for(const [m,p] of [['Page.enable',{}],['Runtime.enable',{}],['Runtime.addBinding',{name:'grytCopy'}],['Runtime.addBinding',{name:'grytPage'}],['Page.addScriptToEvaluateOnNewDocument',{source:script}],['Emulation.setFocusEmulationEnabled',{enabled:true}],['Page.navigate',{url:'http://127.0.0.1:8795/'}]])await send(m,p,s); await wait(900);
const at=async(q)=>(await send('Runtime.evaluate',{expression:`(()=>{const r=document.querySelector('${q}').getBoundingClientRect();return [r.x+30,r.y+r.height/2]})()`,returnByValue:true},s)).result.result.value;
const ev=(type,x,y,o={})=>send('Input.dispatchMouseEvent',{type,x,y,pointerType:'mouse',button:'none',...o},s);
const take=()=>said.splice(0);
for(const q of ['#a','#l','#f','#b','#own']){const [x,y]=await at(q);await ev('mouseMoved',q==='#a'?40:x,q==='#a'?14:y);await wait(80);console.log('over',q,take())}
await ev('mouseMoved',700,12);await wait(80);console.log('beside the text',take());
for(const q of ['#a','#l','#f','#i','#own','#stop']){const [x,y]=await at(q);await ev('mousePressed',x,y,{button:'right',clickCount:1});await ev('mouseReleased',x,y,{button:'right',clickCount:1});await wait(150);console.log('menu',q,take().filter(t=>t.includes('menu')))}
await ev('mousePressed',2,14,{button:'left',clickCount:1});await ev('mouseMoved',110,14,{button:'left',buttons:1});await ev('mouseReleased',110,14,{button:'left',clickCount:1});
console.log('dragged over',(await send('Runtime.evaluate',{expression:'String(getSelection())'},s)).result.result.value); take();
await ev('mousePressed',60,14,{button:'right',clickCount:1});await wait(150);console.log('menu on selection',take().filter(t=>t.includes('menu')));
const [fx,fy]=await at('#f');await ev('mousePressed',fx,fy,{button:'left',clickCount:1});await ev('mouseReleased',fx,fy,{button:'left',clickCount:1});await send('Input.dispatchKeyEvent',{type:'rawKeyDown',key:'a',code:'KeyA',windowsVirtualKeyCode:65,modifiers:2},s);
console.log('ctrl+a (Mac ignores ctrl)',(await send('Runtime.evaluate',{expression:'[f.selectionStart,f.selectionEnd].join()'},s)).result.result.value);
targets.length=0;const [lx,ly]=await at('#l');for(const mod of [2,4]){await ev('mousePressed',lx,ly,{button:'left',clickCount:1,modifiers:mod});await ev('mouseReleased',lx,ly,{button:'left',clickCount:1,modifiers:mod});await wait(400);console.log('mods',mod,'new tabs',targets.splice(0))}
await ev('mousePressed',lx,ly,{button:'middle',clickCount:1});await ev('mouseReleased',lx,ly,{button:'middle',clickCount:1});await wait(400);console.log('middle, new tabs',targets);
await send('Browser.close');srv.close();process.exit(0);
