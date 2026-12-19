'use strict'
const $=id=>document.getElementById(id)
const send=(cmd,payload)=>window.__TAURI__.core.invoke(cmd,payload)
const mac=/^Mac/.test(navigator.platform)
const pane=mac && window.__TAURI__?.window?.getCurrentWindow?.()?.label==='settings'
let prefs={language:'system',units:'binary'}
const prefKey='diskmap.settings.v1'
let saveFailed=false
try{
  const v=JSON.parse(localStorage.getItem(prefKey))
  if(v&&['system','zh','en'].includes(v.language)&&['binary','decimal'].includes(v.units))prefs=v
}catch{saveFailed=true}
let stage='welcome',notice='intro',view,largest=false,metric='logical',reading=false,loading=false
let progress=null,stopping=false,returnFocus=null,scanToken=0
const lang=()=>prefs.language==='system'?(navigator.language.toLowerCase().startsWith('zh')?'zh':'en'):prefs.language
const t=(k,vars={})=>words[lang()][k].replace(/\{(\w+)\}/g,(_,v)=>String(vars[v]))
const number=n=>Number(n).toLocaleString(lang())
function size(n){
 const radix=prefs.units==='binary'?1024:1000
 const suffix=radix===1024?['B','KiB','MiB','GiB','TiB','PiB','EiB']:['B','kB','MB','GB','TB','PB','EB']
 let f=Number(n),u=0
 while(f>=radix&&u<suffix.length-1){f/=radix;u++}
 return f.toLocaleString(lang(),{maximumFractionDigits:2})+' '+suffix[u]
}
function show(next){
 stage=next
 for(const id of ['welcome','working','results'])$(id).hidden=id!==stage
 $('choose').hidden=stage==='welcome'
 $('choose').disabled=reading||loading
}
function welcome(key){
 notice=key
 $('status').textContent=t(key)
 $('help').textContent=t(key==='intro'?'instructions':key==='root'?'retry':'retrySimple')
 show('welcome')
}
function busy(){
 $('progress').setAttribute('aria-label',t('scanning'))
 $('scanned').textContent=progress?t('progress',{items:number(progress.entries),errors:number(progress.errors)}):t('picking')
 $('cancel').disabled=!progress||stopping
 $('cancel').textContent=t(stopping?'stopping':'cancel')
}
function wordsChanged(){
 if(mac)send('settings_language',{zh:lang()==='zh'}).catch(()=>{
   if(!pane)$('settings').hidden=false
 })
 document.documentElement.lang=lang()==='zh'?'zh-Hans':'en'
 for(const el of document.querySelectorAll('[data-t]'))el.textContent=t(el.dataset.t)
 $('metric').setAttribute('aria-label',t('order'))
 $('saveError').textContent=saveFailed?t('saveError'):''
 for(const id of ['language','units'])$(id).value=prefs[id]
 if(pane){document.title=t('heading');return}
 if(stage==='working')busy()
 else if(stage==='results')render()
 else welcome(notice)
}
function settings(){
 if($('prefs').open)return
 returnFocus=document.activeElement
 $('prefs').showModal()
}
$('prefs').addEventListener('close',()=>{
 if(pane){
  send('dismiss_settings').catch(()=>{$('prefs').show();$('done').focus()})
  return
 }
 if(returnFocus?.isConnected&&!returnFocus.closest('[hidden]')&&!returnFocus.disabled)returnFocus.focus({preventScroll:true})
 else $(stage==='results'?'path':stage==='working'?'cancel':'start').focus()
})
$('settings').onclick=settings
if(mac){
 $('settings').hidden=true
 window.showLocalSettings=settings
 window.addEventListener('storage',e=>{
  if(e.key!==prefKey||!e.newValue)return
  try{
   const v=JSON.parse(e.newValue)
   if(v&&['system','zh','en'].includes(v.language)&&['binary','decimal'].includes(v.units)){
    prefs=v;saveFailed=false;wordsChanged()
   }
  }catch{saveFailed=true;wordsChanged()}
 })
 if(pane){
  document.body.classList.add('settings-pane')
  document.querySelector('header').hidden=true
  document.querySelector('main').hidden=true
  window.addEventListener('load',()=>{
   $('prefs').show()
   $('language').focus()
  },{once:true})
 }
}
for(const id of ['language','units'])$(id).onchange=()=>{
 const next={...prefs,[id]:$(id).value}
 try{localStorage.setItem(prefKey,JSON.stringify(next));prefs=next;saveFailed=false}
 catch{saveFailed=true}
 wordsChanged()
}
window.addEventListener('languagechange',()=>{if(prefs.language==='system')wordsChanged()})
function icon(dir){
 const ns='http://www.w3.org/2000/svg'
 const svg=document.createElementNS(ns,'svg'),path=document.createElementNS(ns,'path')
 svg.setAttribute('width','19');svg.setAttribute('height','19');svg.setAttribute('viewBox','0 0 24 24')
 svg.setAttribute('aria-hidden','true')
 path.setAttribute('d',dir?'M2 6Q2 4 4 4H10L13 7H20Q22 7 22 9V18Q22 20 20 20H4Q2 20 2 18Z M2 10H22':'M5 3H14L19 8V21H5Z M14 3V8H19 M9 13H15 M9 16H15')
 path.setAttribute('stroke','currentColor');path.setAttribute('fill','none');path.setAttribute('stroke-width','1.7');path.setAttribute('stroke-linejoin','round')
 svg.append(path);return svg
}
function item(row,total){
 const tr=document.createElement('tr')
 const name=document.createElement('div');name.className='entry'
 const target=row.directory||largest?document.createElement('button'):name
 if(target!==name){
   target.setAttribute('aria-label',t(row.directory?'open':'parent')+' · '+row.name)
   target.onclick=()=>navigate(row.directory?row.id:row.parent,0,false)
   name.append(target)
 }
 const label=document.createElement('span');label.dir='auto'
 if(largest){
   const i=Math.max(row.name.lastIndexOf('/'),row.name.lastIndexOf('\\'))
   label.textContent=row.name.slice(i+1)
   const context=document.createElement('small')
   context.textContent=row.name.slice(0,i+1)
   label.append(context)
 }else label.textContent=row.name
 target.title=row.name;target.append(icon(row.directory),label)
 if(row.partial){const flag=document.createElement('span');flag.className='partial';flag.textContent=t('partial');name.append(flag)}
 tr.insertCell().append(name)
 const n=row[metric],cell=tr.insertCell()
 cell.textContent=size(n);cell.title=BigInt(n).toLocaleString(lang())+' B'
 const percent=Number(total)>0?100*Number(n)/Number(total):0
 const bar=document.createElement('div'),track=document.createElement('progress'),value=document.createElement('span')
 bar.className='share';track.max=100;track.value=percent;track.setAttribute('aria-hidden','true')
 value.textContent=percent>0&&percent<.1?'<0.1%':percent.toFixed(1)+'%'
 bar.append(track,value);tr.insertCell().append(bar)
 return tr
}
function render(){
 const {stats:s,current:v,offset,total,rows}=view
 $('large').setAttribute('aria-pressed',String(largest))
 $('folders').setAttribute('aria-pressed',String(!largest))
 $('up').disabled=largest||!v.id
 $('path').textContent=$('path').title=v.name
 $('metric').value=metric;$('size').textContent=t(metric)+' ↓'
 $('sum').textContent=size(v[metric]);$('sum').title=BigInt(v[metric]).toLocaleString(lang())+' B'
 $('list').replaceChildren(...rows.map(r=>item(r,v[metric])))
 $('none').hidden=rows.length>0
 $('issue').hidden=!(s.errors||s.deep||s.limited)
 $('issue').textContent=[s.limited?t('cap'):'',s.errors||s.deep?t('incomplete',s):''].filter(Boolean).join(' ')
 $('numbers').textContent=t('numbers',{files:number(s.files),folders:number(s.folders)})
 $('position').textContent=t('count',{first:total?number(offset+1):0,last:number(offset+rows.length),all:number(total)})
 $('prev').disabled=offset===0
 $('next').disabled=offset+rows.length>=total
 $('explain').textContent=t('scope')
 $('summary').textContent=t('summary',s)
}
function discard(){
 view=null
 $('list').replaceChildren()
 $('path').textContent=$('path').title=''
}
function fail(e){
 discard()
 const key=Object.hasOwn(words.en,String(e))?String(e):'failed'
 welcome(key)
}
async function navigate(id,offset=0,files=largest){
 if(loading||reading)return
 loading=true;$('choose').disabled=true
 try{
   const data=await send('page',{id,largest:files,metric,offset})
   largest=files;view=data
   render();show('results')
   $('scroll').scrollTop=0
   if(!$('prefs').open)$('path').focus()
 }catch(e){fail(e)}
 finally{loading=false;$('choose').disabled=false}
}
async function choose(){
 if(reading||loading||$('prefs').open)return
 const key=++scanToken
 reading=true;progress=null;stopping=false
 show('working');busy()
 async function tick(){
   if(!reading||key!==scanToken)return
   try{
    const s=await send('progress')
    if(reading&&key===scanToken&&s){progress=s;busy()}
   }catch{}
   if(reading&&key===scanToken)setTimeout(tick,150)
 }
 setTimeout(tick,100)
 try{
  const ok=await send('choose')
  reading=false
  if(ok){view=null;await navigate(0,0,false)}
  else if(view){render();show('results')}
  else welcome(notice)
 }catch(e){fail(e)}
 finally{reading=false;$('choose').disabled=false}
}
$('start').onclick=$('choose').onclick=choose
$('cancel').onclick=async()=>{
 if(!reading||stopping)return
 stopping=true;busy()
 try{await send('cancel')}catch{stopping=false;busy()}
}
$('forget').onclick=async()=>{
 if(loading||reading)return
 loading=true
 try{await send('forget');discard();welcome('intro');$('start').focus()}
 catch(e){fail(e)}finally{loading=false}
}
$('metric').onchange=()=>{
 if(loading){$('metric').value=metric;return}
 metric=$('metric').value;navigate(view.current.id)
}
$('up').onclick=()=>navigate(view.current.parent)
$('folders').onclick=()=>navigate(0,0,false)
$('large').onclick=()=>navigate(0,0,true)
$('prev').onclick=()=>navigate(view.current.id,Math.max(0,view.offset-100))
$('next').onclick=()=>navigate(view.current.id,view.offset+view.rows.length)
document.addEventListener('keydown',e=>{
 if(e.isComposing||e.repeat)return
 if(pane){
  if(e.key==='Escape'){e.preventDefault();$('prefs').close()}
  return
 }
 if((!mac||!$('settings').hidden)&&(e.ctrlKey||e.metaKey)&&e.key===','){e.preventDefault();settings();return}
 if($('prefs').open)return
 if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='o'){e.preventDefault();choose()}
 if(e.key==='Escape'&&reading&&progress)$('cancel').click()
 if(e.altKey&&e.key==='ArrowLeft'&&stage==='results'){e.preventDefault();$('up').click()}
})
wordsChanged()
