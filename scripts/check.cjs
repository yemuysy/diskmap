'use strict'
const assert=require('node:assert/strict'),fs=require('node:fs'),vm=require('node:vm')
const read=p=>fs.readFileSync(p,'utf8')
const words=vm.runInNewContext(read('ui/messages.js')+'\n;words')
const keys=Object.keys(words.zh).sort()
assert.deepEqual(keys,Object.keys(words.en).sort())
const tokens=s=>(s.match(/\{\w+\}/g)||[]).sort()
for(const key of keys){
  assert.ok(words.en[key]&&words.zh[key],key)
  assert.deepEqual(tokens(words.en[key]),tokens(words.zh[key]),key)
}
for(const [,name] of [...read('ui/index.html').matchAll(/data-t="(\w+)"/g),...read('ui/app.js').matchAll(/\bt\('(\w+)'/g)])assert.ok(keys.includes(name),name)
const config=JSON.parse(read('tauri.conf.json'))
assert.equal(config.version,read('Cargo.toml').match(/\nversion = "([^"]+)"/)[1])
new vm.Script(read('ui/app.js'))
console.log(config.productName,config.version,keys.length,'bilingual strings / 双语文案')
