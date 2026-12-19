import fs from "fs";
const bytes=fs.readFileSync(process.argv[2]);
const {instance}=await WebAssembly.instantiate(bytes,{});
const e=instance.exports, enc=new TextEncoder(), dec=new TextDecoder();
function write(s){const b=enc.encode(s);const p=e.fm_alloc(b.length);new Uint8Array(e.memory.buffer,p,b.length).set(b);return[p,b.length];}
function result(){return dec.decode(new Uint8Array(e.memory.buffer,e.fm_result_ptr(),e.fm_result_len()));}
e.fm_reset();
let [np,nl]=write("doc.md"); let [tp,tl]=write("# Title\nalpha dose 5 mg beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau\n");
e.fm_add_document(np,nl,tp,tl);
let [qp,ql]=write("alpha dose"); e.fm_search(qp,ql,5); const search=result();
let [gp,gl]=write("alpha dose"); e.fm_goal(gp,gl,200); const goal=result();
const ok=search.includes("alpha")&&goal.length>10;
console.log(ok?"WASM parity PASS search+goal":"WASM parity FAIL "+search.slice(0,120)+" | "+goal.slice(0,120));
process.exit(ok?0:1);
