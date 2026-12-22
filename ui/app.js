'use strict';
const $=id=>document.getElementById(id);
const post=(cmd,data={})=>window.ipc.postMessage(JSON.stringify({cmd,...data}));
const paths={
 pin:'M15 3l6 6-3 1-4 5-1 4-8-8 4-1 5-4zM9 15l-6 6',
 settings:'M10 2h4l.7 2.6 2 .9 2.5-1.1 2.2 3.7-2.1 2.1v3.6l2.1 2.1-2.2 3.7-2.5-1.1-2 .9L14 22h-4l-.7-2.6-2-.9-2.5 1.1-2.2-3.7 2.1-2.1v-3.6L2.6 8.1l2.2-3.7 2.5 1.1 2-.9z M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0',
 close:'M6 6l12 12M18 6L6 18',
 search:'M17.5 10.5a7 7 0 1 1-14 0 7 7 0 1 1 14 0M16 16l5 5',
 layers:'M12 3l10 5-10 5L2 8zM2 12l10 5 10-5M2 16l10 5 10-5',
 text:'M4 7V4h16v3M12 5v15m-4 0h8',
 image:'M6 3h12q3 0 3 3v12q0 3-3 3H6q-3 0-3-3V6q0-3 3-3M4 18l6-6 4 4 3-3 4 4M17 8a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0',
 star:'M12 2.6l3 6.1 6.8 1-4.9 4.8 1.1 6.8-6-3.2-6 3.2 1.1-6.8-4.9-4.8 6.8-1z',
 pause:'M8 5v14M16 5v14',play:'M6 4l13 8-13 8z',
 back:'M20 12H4m7-7-7 7 7 7',
 lock:'M7 10V7a5 5 0 0 1 10 0v3M6 10h12q2 0 2 2v7q0 2-2 2H6q-2 0-2-2v-7q0-2 2-2M12 14v3',
 quit:'M12 2v10M6 5.5a9 9 0 1 0 12 0',
 copy:'M10 9h9q2 0 2 2v8q0 2-2 2h-9q-2 0-2-2v-8q0-2 2-2M15 6V5q0-2-2-2H5Q3 3 3 5v8q0 2 2 2',
 preview:'M2 12Q12-4 22 12 12 28 2 12M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
 delete:'M3 6h18M9 6V3h6v3M5 6l1 13q0 2 2 2h8q2 0 2-2l1-13M10 10v7M14 10v7'
};
function icon(node,name){
 const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
 svg.setAttribute('viewBox','0 0 24 24');
 const path=document.createElementNS(svg.namespaceURI,'path');
 path.setAttribute('d',paths[name]);svg.append(path);node.replaceChildren(svg);
 if(node.title)node.setAttribute('aria-label',node.title);
}
document.querySelectorAll('[data-icon]').forEach(el=>icon(el,el.dataset.icon));
const media=matchMedia('(prefers-color-scheme:dark)');
let prefs,draft,startup,registered,kind='all',token=0,selected=-1,paused=false;
let recording=false,detailId=0,confirmAction,toastTimer,searchTimer;
let counts={},pinned=false;
function toast(text,delay=2300){
 clearTimeout(toastTimer);$('toast').textContent=text;$('toast').hidden=false;
 toastTimer=setTimeout(()=>$('toast').hidden=true,delay);
}
const hyperDefaults={frost:58,refraction:58,saturation:44};
const acrylicDefaults={acrylic_transparency:54,acrylic_hue:160,acrylic_saturation:14};
const sliders=Object.keys({...hyperDefaults,...acrylicDefaults});
const root=document.documentElement;
function updateGlass(status){
 const acrylic=(draft||prefs).material==='acrylic';
 root.classList.toggle('live',!acrylic&&status==='running');
 root.classList.toggle('acrylic',acrylic&&status==='acrylic');
 $('liveStatus').textContent=({running:'运行中',acrylic:'已启用',starting:'启动中…',off:'待启动',failed:'暂不可用'})[status];
 if(status==='failed')toast((acrylic?'亚克力':'实时折射')+'暂不可用，下次打开窗口时会重试',3600);
}
function paint(p){
 const dark=p.theme==='dark'||(p.theme==='system'&&media.matches);
 root.classList.toggle('dark',dark);
 for(const name of sliders)$(name+'Value').value=p[name]+(name==='acrylic_hue'?'°':'%');
 const t=p.acrylic_transparency/100;
 root.style.setProperty('--hue',String(p.acrylic_hue));
 root.style.setProperty('--sat',p.acrylic_saturation+'%');
 root.style.setProperty('--lightness',dark?'15%':'88%');
 root.style.setProperty('--tint-alpha',String(1-t));
 root.style.setProperty('--panel-alpha',String(.97-.34*t));
 return dark;
}
function apply(p){
 const dark=paint(p);
 const {material,frost,refraction,saturation}=p;
 post('material',{style:{material,frost,refraction,saturation},dark});
}
media.onchange=()=>{if((draft||prefs)?.theme==='system')apply(draft||prefs)};
document.querySelector('header').onmousedown=e=>{
 if(!e.target.closest('button')&&e.button===0)post('drag');
};
document.ondragstart=e=>e.preventDefault();
for(const edge of ['n','s','w','e','nw','ne','sw','se']){
 const handle=document.createElement('div');
 handle.className='resize '+edge;
 handle.style.cursor=edge+'-resize';
 let start;
 handle.onpointerdown=e=>{
  if(e.button!==0)return;
  e.preventDefault();handle.setPointerCapture(e.pointerId);
  start=[e.screenX,e.screenY];post('startResize');
 };
 handle.onpointermove=e=>{
  if(start)post('resize',{edge,dx:e.screenX-start[0],dy:e.screenY-start[1]});
 };
 handle.onpointerup=e=>{handle.onpointermove(e);handle.releasePointerCapture(e.pointerId)};
 handle.onlostpointercapture=()=>{if(start){start=null;post('endResize')}};

 $('app').append(handle);
}
function elem(parent,tag,cls,text){
 const el=document.createElement(tag);el.className=cls;
 if(text!==undefined)el.textContent=text;parent.append(el);return el;
}
function age(stamp){
 const delta=Math.max(0,Date.now()/1000-stamp);
 if(delta<60)return '刚刚';
 if(delta<3600)return Math.floor(delta/60)+' 分钟前';
 if(delta<86400)return Math.floor(delta/3600)+' 小时前';
 return new Date(stamp*1000).toLocaleDateString('zh-CN');
}
setInterval(()=>document.querySelectorAll('time').forEach(n=>n.textContent=age(n.dataset.stamp)),30000);
// Copy on the first click. Only dismissal waits for Windows' double-click interval.
let doubleClickMs=500,requestId=0,pending;
function cancelCard(){
 clearTimeout(pending?.timer);pending=null;
}
function resetSearch(){
 $('search').value='';kind='all';
}
function copied(){
 $('detail').close();
 if(!pinned){resetSearch();post('hide')}else toast('已复制到剪贴板');
}
function finishCard(){
 if(!pending||pending.seq===undefined||(!pending.paste&&!pending.elapsed))return;
 const {request,seq,paste}=pending;
 cancelCard();
 if(paste)post('paste',{request,seq});else copied();
}
function clickCard(e,id){
 if(e.detail===2&&pending?.id===id){
  pending.paste=true;finishCard();return;
 }
 if(e.detail>2)return;
 cancelCard();
 if(!e.detail){post('copy',{id});return}
 const request=++requestId;
 pending={id,request,timer:setTimeout(()=>{
  if(pending?.request===request){pending.elapsed=true;finishCard()}
 },doubleClickMs)};
 post('copy',{id,request});
}
window.addEventListener('blur',cancelCard);
document.addEventListener('pointerdown',e=>{
 if(!pending)return;
 const card=e.target.closest('.card');
 if(e.button!==0||e.target.closest('button')||card?.dataset.id!==String(pending.id))cancelCard();
 else clearTimeout(pending.timer);
});
document.addEventListener('pointercancel',cancelCard);
function addCard(x){
 const card=elem($('items'),'article','card');
 card.title=(x.name?x.name+' · ':'')+'单击复制，双击粘贴到原窗口';
 card.dataset.id=x.id;
 card.onclick=e=>clickCard(e,x.id);
 if(x.w){
  const pic=elem(card,'div','pic');
  const thumb=elem(pic,'img','');thumb.src='data:image/png;base64,'+x.thumb;
  const desc=elem(pic,'div','picInfo');
  elem(desc,'strong','filename',x.name||'图片');elem(desc,'p','',x.w+' × '+x.h+' 像素');
 }else{
  if(x.name)elem(card,'strong','filename documentName',x.name);
  elem(card,'div','excerpt',x.label.trim()||'（空白文本）');
 }
 const meta=elem(card,'div','meta');
 const tag=elem(meta,'div','tag '+(x.w?'image':''));
 icon(elem(tag,'i',''),x.w?'image':'text');
 const extension=x.name?.split('.').pop()?.toUpperCase();
 elem(tag,'span','',extension||(x.w?'PNG':'文本'));
 if(!x.w)elem(meta,'span','',x.h.toLocaleString()+' 字');
 const time=elem(meta,'time','',age(x.stamp));
 time.dataset.stamp=x.stamp;time.title=new Date(x.stamp*1000).toLocaleString();
 elem(meta,'div','space');
 const actions=elem(meta,'div','actions');
 for(const [cmd,title] of [['delete','删除'],['star',x.star?'取消收藏':'收藏'],['preview','预览'],['copy','复制']]){
  const b=elem(actions,'button',cmd+(cmd==='star'&&x.star?' marked':''));
  b.title=title;icon(b,cmd);
  b.onclick=e=>{e.stopPropagation();cancelCard();if(cmd==='delete')remove(x.id);else post(cmd,{id:x.id})};
 }
}
function query(more=false){
 const offset=more?$('items').childElementCount:0;
 if(!more){selected=-1;$('history').scrollTop=0}
 $('more').hidden=true;
 $('clear').hidden=!$('search').value;$('hint').hidden=!$('clear').hidden;
 for(const b of $('tabs').children)b.classList.toggle('on',kind===b.dataset.kind);
 post('list',{query:{kind,search:$('search').value,offset,token:++token}});
}
function empty(){
 const msg=$('search').value?['没有匹配的记录','换个关键词或切换分类试试']:
 kind==='star'?['还没有收藏','点击记录旁的星标，方便下次查找']:
 paused?['已暂停记录','点击左下角的按钮恢复记录']:
 kind==='image'?['还没有图片','复制图片或截图后，会出现在这里']:
 kind==='text'?['还没有文本','复制的文字会出现在这里']:
 ['从一次复制开始','复制文字或截图后，就能在这里找回。'];
 $('empty').querySelector('h2').textContent=msg[0];$('empty').querySelector('p').textContent=msg[1];
}
function keys(){
 $('keys').replaceChildren();
 if(!registered){$('keys').textContent='快捷键冲突 · 点击修改';return}
 elem($('keys'),'span','','呼出');
 prefs.hotkey.split('+').forEach(k=>elem($('keys'),'kbd','',k));
}
function confirmBox(title,msg,action){
 $('confirm').querySelector('h2').textContent=title;
 $('confirm').querySelector('p').textContent=msg;
 confirmAction=action;$('confirm').showModal();$('no').focus();
}
$('no').onclick=()=>$('confirm').close();
$('yes').onclick=()=>{$('confirm').close();confirmAction()};
function remove(id){
 confirmBox('删除这条记录？','将从本地历史中永久删除，系统剪贴板不会改变。',()=>{
  $('detail').close();post('delete',{id})
 });
}
$('closePreview').onclick=()=>$('detail').close();
$('detail').onclose=()=>$('content').replaceChildren();
$('remove').onclick=()=>remove(detailId);
$('take').onclick=()=>post('copy',{id:detailId});
for(const b of $('tabs').children)b.onclick=()=>{kind=b.dataset.kind;query()};
$('search').oninput=()=>{clearTimeout(searchTimer);searchTimer=setTimeout(()=>query(),150)};
$('clear').onclick=()=>{$('search').value='';query();$('search').focus()};
$('more').onclick=()=>query(true);
$('pin').onclick=()=>post('top');
$('pause').onclick=()=>post('pause');
$('hide').onclick=()=>post('hide');
$('quit').onclick=()=>post('quit');
function renderDraft(){
 for(const name of ['theme','mode','material']){
  for(const b of $(name).children)b.classList.toggle('on',b.dataset.value===draft[name]);
 }
 const acrylic=draft.material==='acrylic';
 $('hyperSliders').hidden=$('hyperNote').hidden=acrylic;
 $('acrylicSliders').hidden=$('acrylicNote').hidden=!acrylic;
 $('materialName').textContent=acrylic?'Windows 系统模糊':'实时桌面折射';
 for(const name of sliders)$(name).value=draft[name];
 const days=draft.mode==='days';
 $('unit').textContent=days?'天':'条';$('limit').max=days?3650:10000;
 $('retention').textContent=(days?'可设 1–3650 天':'可设 1–10000 条')+'，超出范围自动删除，包含收藏。';
 $('record').textContent=recording?'请按组合键…':draft.hotkey;
}
function previewSliders(){
 if(draft.material==='acrylic')paint(draft);
 else apply(draft);
}
for(const name of sliders){
 $(name).oninput=()=>{draft[name]=Number($(name).value);previewSliders()};
}
$('resetGlass').onclick=()=>{
 Object.assign(draft,draft.material==='acrylic'?acrylicDefaults:hyperDefaults);
 renderDraft();previewSliders();
};
$('import_text').onchange=()=>{
 $('fileLimit').hidden=!$('import_text').checked;
 $('text_mb').disabled=!$('import_text').checked;
};
function openSettings(){
 draft={...prefs};$('startup').checked=startup;$('limit').value=draft.limit;
 for(const name of ['import_images','import_text'])$(name).checked=draft[name];
 $('text_mb').value=draft.text_mb;$('import_text').onchange();
 $('home').hidden=true;$('panel').hidden=false;renderDraft();
 $('panel').querySelector('.scroll').scrollTop=0;
}
function home(){
 recording=false;draft=null;$('panel').hidden=true;$('home').hidden=false;
 apply(prefs);query();
}
$('back').onclick=$('cancel').onclick=home;
$('settings').onclick=()=>$('panel').hidden?openSettings():home();
$('keys').onclick=openSettings;
for(const name of ['theme','mode','material']){
 for(const b of $(name).children)b.onclick=()=>{
  if(draft[name]===b.dataset.value)return;
  draft[name]=b.dataset.value;
  if(name==='mode')$('limit').value=draft.mode===prefs.mode?prefs.limit:(draft.mode==='days'?30:200);
  else apply(draft);
  renderDraft();
 };
}
$('record').onclick=()=>{recording=!recording;renderDraft()};
$('record').onblur=()=>{if(draft){recording=false;renderDraft()}};
$('save').onclick=()=>{
 if(!$('limit').reportValidity()||!$('text_mb').reportValidity())return;
 for(const name of ['import_images','import_text'])draft[name]=$(name).checked;
 if(draft.import_text)draft.text_mb=Number($('text_mb').value);
 draft.limit=Number($('limit').value);
 const save=()=>post('save',{prefs:draft,startup:$('startup').checked});
 if(counts.all&&(draft.mode!==prefs.mode||draft.limit<prefs.limit)){
  confirmBox('应用新的清理规则？','只保留最近 '+draft.limit+$('unit').textContent+'。超出范围的记录和收藏将立即删除，无法撤销。',save);
 }else save();
};
document.onkeydown=e=>{
 cancelCard();
 if(e.isComposing)return;
 if(recording){
  e.preventDefault();
  if(e.key==='Escape'){recording=false;renderDraft();return}
  if(['Control','Alt','Shift','Meta'].includes(e.key))return;
  const parts=[e.ctrlKey&&'Ctrl',e.altKey&&'Alt',e.shiftKey&&'Shift',e.metaKey&&'Win'].filter(Boolean);
  const key=e.code.replace(/^Key|^Digit/,'');
  if(!parts.length||!/^([A-Z0-9]|Space|F([1-9]|1[0-2]))$/.test(key)){toast('请按修饰键 + 字母、数字、空格或 F1–F12');return}
  draft.hotkey=parts.concat(key).join('+');recording=false;renderDraft();return;
 }
 if(document.querySelector('dialog[open]'))return;
 if(e.key==='Escape'){
  e.preventDefault();
  if(draft)home();else if($('search').value)$('clear').click();else post('hide');
  return;
 }
 if(draft)return;
 if(e.ctrlKey&&e.key.toLowerCase()==='f'){e.preventDefault();$('search').select();return}
 const cards=$('items').children;
 if(!cards.length)return;
 if(e.key==='ArrowUp'||e.key==='ArrowDown'){
  e.preventDefault();cards[selected]?.classList.remove('current');
  selected=Math.min(cards.length-1,Math.max(0,selected+(e.key==='ArrowDown'?1:-1)));
  cards[selected].classList.add('current');cards[selected].scrollIntoView({block:'nearest'});
 }else if(e.key==='Enter'&&!e.target.closest('button')){
  e.preventDefault();cards[Math.max(selected,0)].click();
 }
};
window.receive=m=>{
 switch(m.type){
  case 'init':
   doubleClickMs=m.doubleClickMs||500;
   prefs=m.prefs;startup=m.startup;registered=m.registered;keys();paint(prefs);
   if(prefs.theme==='system')apply(prefs);break;
  case 'hidden':cancelCard();updateGlass('off');break;
  case 'resetSearch':resetSearch();break;
  case 'show':
   cancelCard();
   paint(draft||prefs);updateGlass(m.status||'off');
   if(m.settings){if(!draft)openSettings();query()}
   else if(!draft&&!document.querySelector('dialog[open]')){query();$('search').focus();$('search').select()}
   if(m.warning)toast(m.warning,4800);break;
  case 'list':
   if(m.token!==token)break;
   counts=m.counts;
   for(const b of $('tabs').children){
    const n=counts[b.dataset.kind];b.querySelector('small').textContent=n>999?'999+':n||'';
   }
   if(!m.offset)$('items').replaceChildren();
   m.items.forEach(addCard);
   $('more').hidden=!m.more;$('empty').hidden=!!$('items').childElementCount;
   empty();break;
  case 'changed':if(document.visibilityState==='visible')query();break;
  case 'preview':{
   detailId=m.id;const view=$('content');view.replaceChildren();
   const title=$('detail').querySelector('h2');
   title.textContent=m.name||'内容预览';title.title=title.textContent;
   if(m.image)elem(view,'img','').src='data:image/png;base64,'+m.body;
   else view.textContent=m.body;
   $('detail').showModal();view.scrollTop=0;break;
  }
  case 'copied':
   if(m.request==null)copied();
   else if(pending?.request===m.request){pending.seq=m.seq;finishCard()}
   break;
  case 'paused':
   paused=m.value;$('state').textContent=paused?'已暂停':'正在记录';
   $('pause').classList.toggle('stopped',paused);
   icon($('pause').querySelector('i'),paused?'play':'pause');empty();break;
  case 'top':pinned=m.value;$('pin').classList.toggle('on',pinned);toast(pinned?'窗口已置顶，复制后保持打开':'已取消置顶');break;
  case 'saved':prefs=m.prefs;startup=m.startup;registered=true;keys();home();toast('设置已保存');break;
  case 'glassStatus':updateGlass(m.status);break;
  case 'error':toast(m.message,4600);break;
 }
};
post('ready');
