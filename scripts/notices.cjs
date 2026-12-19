'use strict';
// Generate notices from the exact normal dependencies used for the selected desktop target.
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {execFileSync}=require('node:child_process');
const triple=process.argv[2]||'x86_64-pc-windows-msvc';
assert.match(triple,/^(x86_64-pc-windows-(gnu|msvc)|x86_64-unknown-linux-gnu|(aarch64|x86_64)-apple-darwin)$/);
const args=['metadata','--format-version','1','--locked','--offline','--features','desktop','--filter-platform',triple];
const meta=JSON.parse(execFileSync('cargo',args,{encoding:'utf8',maxBuffer:64*1024*1024}));
const pkgs=new Map(meta.packages.map(p=>[p.id,p]));
const graph=new Map(meta.resolve.nodes.map(n=>[n.id,n.deps]));
const ids=new Set();
function visit(id){
 if(ids.has(id))return;
 ids.add(id);
 for(const d of graph.get(id))if(d.dep_kinds.some(k=>k.kind===null))visit(d.pkg);
}
visit(meta.resolve.root);ids.delete(meta.resolve.root);
const records=[...ids].map(id=>pkgs.get(id)).sort((a,b)=>(a.name+' '+a.version).localeCompare(b.name+' '+b.version,'en'));
const notices=['DiskMap · '+triple,'第三方组件和原始许可声明 / Dependencies and upstream license notices',
 'The MIT license for DiskMap applies to its own sources. Other components retain their upstream licenses.',
 'DiskMap 的 MIT 许可仅适用于自身源码。第三方组件沿用各自的许可。',
 ...(triple.includes('windows')?['Microsoft Edge WebView2 runtime and loader / Microsoft Edge WebView2 运行时及加载程序',
 'https://developer.microsoft.com/microsoft-edge/webview2/']:[]), ''];
const contents=new Map();
for(const p of records){
 const id=p.name+' '+p.version;
 const root=path.dirname(p.manifest_path);
 notices.push(id+' · '+(p.license||'see original license')+' · https://crates.io/crates/'+p.name+'/'+p.version);
 const flat=fs.readdirSync(root,{withFileTypes:true}).filter(f=>f.isFile()&&/^(licen[cs]e|unlicense|notice|copying|copyright)([_.-]|$)/i.test(f.name)).map(f=>f.name);
 for(const name of flat){
    const value=fs.readFileSync(path.join(root,name),'utf8').replace(/\r\n/g,'\n').trim();
    if(!value||value.includes('\0'))continue;
    if(!contents.has(value))contents.set(value,[]);
    contents.get(value).push(id+' / '+name);
 }
}
for(const [body,sources] of contents)notices.push('','='.repeat(60),...sources,'',body);
fs.mkdirSync('target',{recursive:true});
fs.writeFileSync('target/THIRD-PARTY.txt',notices.join('\n')+'\n');
console.log(records.length+' dependencies / 依赖项, '+contents.size+' distinct notices / 独立声明');
