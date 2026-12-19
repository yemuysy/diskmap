'use strict'
const {chromium}=require(process.env.DISKMAP_PLAYWRIGHT||'playwright')
const {pathToFileURL}=require('node:url'),path=require('node:path'),assert=require('node:assert/strict')
function fake(){
 const sizes={entries:10023,files:10000,folders:23,duplicates:3,skipped:1,errors:1,deep:0,limited:false}
 const parent='D:\\Samples\\原始素材及存档\\Project review'
 const make=(id,name,logical,directory,allocated=logical+10)=>({id,name,directory,logical:String(logical),allocated:String(allocated),parent:id>5?1:0,partial:false})
 const rows=[make(1,'Media · 影像素材',12310000000,true,8240000000),make(2,'Build archives',3957000000,true),make(3,'2026-12-export.zip',1998000000,false),make(4,'画板与源文件',860000000,true),make(5,'Notes',100000000,true)]
 const root=make(0,parent,19225000000,true,15155000000)
 const large=Array.from({length:105},(_,i)=>make(i+10,parent+'\\Media · 影像素材\\'+'资料'.repeat(37)+'\\clip-'+i+'.mp4',2000000000/(i+1)|0,false))
 window.nextChoice='scan';window.calls=[]
 window.__TAURI__={core:{invoke:async(cmd,p)=>{
  window.calls.push(cmd)
  if(cmd==='choose'){
   if(window.nextChoice==='root')throw 'root'
   if(window.nextChoice==='pick-cancel')return false
   if(window.nextChoice==='long')return new Promise((_,reject)=>{window.cancelJob=()=>reject('cancelled')})
   return true
  }
  if(cmd==='cancel')window.cancelJob()
  if(cmd==='progress')return sizes
  if(cmd==='page'){
    const data=p.largest?large:p.id?[make(20,'<script>alert(1)</script>',12310000000,false)]:rows
    return {stats:sizes,current:p.id?{...rows[0],name:parent+'\\'+rows[0].name}:root,total:data.length,offset:p.offset,rows:data.slice(p.offset,p.offset+100)}
  }
 }}}
}
;(async()=>{
 const browser=await chromium.launch({executablePath:process.env.DISKMAP_BROWSER,headless:true,args:['--disable-background-networking','--disable-sync','--disable-gpu']})
 try{
 for(const [locale,theme,w,h,lang] of [['zh-CN','light',1040,710,'zh'],['en-US','dark',560,500,'en'],['zh-CN','dark',560,460,'zh'],['en-US','light',1080,720,'en']]){
  const id=lang+'-'+theme
  const c=await browser.newContext({locale,colorScheme:theme,viewport:{width:w,height:h},offline:true})
  await c.addInitScript(fake)
  const page=await c.newPage(),errors=[]
  page.on('pageerror',e=>errors.push(e.message))
  page.setDefaultTimeout(2500)
  const el=s=>page.locator('#'+s)
  await page.goto(pathToFileURL(path.resolve('ui/index.html')).href)
  assert.deepEqual(await page.evaluate(()=>window.calls),[])
  assert.equal(await el('start').innerText(),lang==='zh'?'选择文件夹…':'Choose folder…')
  await el('start').click();await el('results').waitFor()
  assert.equal(await page.locator('#list tr').count(),5)
  assert.equal(await el('issue').isVisible(),true)
  assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true)
  if(process.env.DISKMAP_CAPTURE)await page.screenshot({path:id+'.png'})
  await page.locator('#list button').first().click()
  assert.equal(await page.locator('#list script').count(),0)
  assert.match(await el('list').innerText(),/<script>/)
  await page.keyboard.press('Alt+ArrowLeft')
  await page.waitForFunction(()=>document.querySelector('#list').children.length===5)
  await el('large').click();await el('next').click()
  assert.equal(await page.locator('#list tr').count(),5)
  assert.equal(await el('next').isDisabled(),true)
  await el('prev').click()
  assert.equal(await page.locator('#list tr').count(),100)
  await el('metric').selectOption('allocated')
  await el('scroll').evaluate(v=>v.scrollTop=300)
  await el('settings').focus()
  await page.keyboard.press('Control+,')
  await el('prefs').waitFor()
  await el('language').selectOption(lang==='zh'?'en':'zh')
  await el('units').selectOption('decimal')
  assert.match(await el('sum').innerText(),/GB/)
  assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true)
  if(process.env.DISKMAP_CAPTURE)await page.screenshot({path:id+'-settings.png'})
  await page.keyboard.press('Escape')
  assert.equal(await page.evaluate(()=>document.activeElement.id),'settings')
  assert.ok(await el('scroll').evaluate(v=>v.scrollTop)>0)
  await el('choose').evaluate(()=>window.nextChoice='pick-cancel')
  await el('choose').click()
  await el('results').waitFor()
  await el('forget').click()
  assert.equal(await el('list').innerText(),'')
  await page.reload()
  assert.equal(await el('start').innerText(),lang==='en'?'选择文件夹…':'Choose folder…')
  await el('settings').click()
  assert.equal(await el('units').inputValue(),'decimal')
  await page.evaluate(()=>{Storage.prototype.setItem=()=>{throw new Error()}})
  await el('units').selectOption('binary')
  assert.equal(await el('units').inputValue(),'decimal')
  assert.ok((await el('saveError').innerText()).length>0)
  await el('done').click()
  await page.evaluate(()=>window.nextChoice='root')
  await el('start').click()
  assert.match(await el('status').innerText(),/无法读取|Could not read/)
  await page.evaluate(()=>window.nextChoice='long')
  await page.keyboard.press('Control+o')
  await page.waitForFunction(()=>!document.querySelector('#cancel').disabled)
  await page.keyboard.press('Escape')
  await el('welcome').waitFor()
  assert.match(await el('status').innerText(),/已取消|Scan cancelled/)
  assert.deepEqual(errors,[])
  console.log(id,w,h,'PASS')
  await c.close()
 }
 for(const [locale,label] of [['en-US','DiskMap Settings'],['zh-CN','DiskMap 设置']]){
  const c=await browser.newContext({locale,offline:true,viewport:{width:500,height:344}})
  await c.addInitScript(()=>{
   window.calls=[]
   window.__TAURI__={core:{invoke:async(cmd)=>{window.calls.push(cmd)}}}
   Object.defineProperty(navigator,'platform',{value:'MacIntel'})
   const label=location.hash==='#settings'?'settings':'main'
   window.__TAURI__.window={getCurrentWindow:()=>({label})}
  })
  const open=async suffix=>{
   const page=await c.newPage()
   await page.goto(pathToFileURL(path.resolve('ui/index.html')).href+suffix)
   return page
  }
  const main=await open(''),pane=await open('#settings')
  assert.equal(await main.locator('#settings').isVisible(),false)
  assert.equal(await pane.title(),label)
  assert.equal(await pane.locator('main').isVisible(),false)
  await pane.waitForFunction(()=>document.activeElement.id==='language',null,{timeout:1800})
  assert.equal(await pane.evaluate(()=>document.activeElement.id),'language')
  assert.ok(await pane.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  await pane.locator('#language').selectOption(locale==='en-US'?'zh':'en')
  await main.waitForFunction(lang=>document.documentElement.lang===lang,locale==='en-US'?'zh-Hans':'en',{timeout:2000})
  await pane.keyboard.press('Escape')
  await pane.waitForFunction(()=>window.calls.includes('dismiss_settings'),null,{timeout:2000})
  assert.deepEqual(await pane.evaluate(()=>window.calls),['settings_language','settings_language','dismiss_settings'])
  assert.equal(await main.evaluate(()=>window.calls.includes('choose')),false)
  await c.close()
  console.log('Simulated Mac settings IPC',locale,'PASS')
 }
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
