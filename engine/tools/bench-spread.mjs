import { readFileSync, existsSync } from 'node:fs';
const load = (f) => JSON.parse(readFileSync(f, 'utf8'));
// Usage: node tools/bench-spread.mjs label=run1.json,run2.json,... [label2=...]
// Each file is the output of `node bench/bench.mjs --programs workloads --out FILE`.
// Reports the geomean per run, its spread, and per-program ratio and run-to-run spread.
const sets = {};
for (const a of process.argv.slice(2)) {
  const [label, files] = a.split('=');
  sets[label] = files.split(',').filter(existsSync).map(load);
}
if (!Object.keys(sets).length) { console.error('usage: bench-spread.mjs label=a.json,b.json ...'); process.exit(2); }
const mean = a => a.reduce((x,y)=>x+y,0)/a.length;
const sd = a => Math.sqrt(a.reduce((s,x)=>s+(x-mean(a))**2,0)/(a.length-1));
const cv = a => 100*sd(a)/mean(a);
for (const [name, runs] of Object.entries(sets)) {
  const g = runs.map(r => r.geometricMeanEngine32OverQuickjs);
  console.log(`\n== ${name}  n=${runs.length}  cpu=${runs[0].cpu}`);
  console.log(`geomean engine/QuickJS per run: ${g.join(' ')}   mean ${mean(g).toFixed(3)} sd ${sd(g).toFixed(3)} range ${Math.min(...g)}..${Math.max(...g)}`);
  const names = runs[0].programs.map(p=>p.name);
  let qcvs=[], ecvs=[];
  const rows = names.map(n => {
    const ps = runs.map(r => r.programs.find(p=>p.name===n));
    const q = ps.map(p=>p.quickjsMs), e = ps.map(p=>p.engine32Ms), ra = ps.map(p=>p.engineVsQuickjs);
    qcvs.push(cv(q)); ecvs.push(cv(e));
    return { n, qMs: mean(q), eMs: mean(e), ratio: mean(ra), ratioSd: sd(ra), qcv: cv(q), ecv: cv(e), qmax: 100*(Math.max(...q)-Math.min(...q))/mean(q) };
  });
  console.log('program'.padEnd(16),'qjs ms','eng ms','ratio','±sd','qjs cv%','eng cv%','qjs max-min%');
  for (const r of rows) console.log(r.n.padEnd(16), r.qMs.toFixed(0).padStart(6), r.eMs.toFixed(0).padStart(6), r.ratio.toFixed(2).padStart(5), r.ratioSd.toFixed(2).padStart(4), r.qcv.toFixed(1).padStart(7), r.ecv.toFixed(1).padStart(7), r.qmax.toFixed(1).padStart(8));
  console.log(`median QuickJS cv ${[...qcvs].sort((a,b)=>a-b)[Math.floor(qcvs.length/2)].toFixed(1)}%  worst ${Math.max(...qcvs).toFixed(1)}%   median engine cv ${[...ecvs].sort((a,b)=>a-b)[Math.floor(ecvs.length/2)].toFixed(1)}%  worst ${Math.max(...ecvs).toFixed(1)}%`);
  console.log(`programs over 2x (mean ratio): ${rows.filter(r=>r.ratio>2).length}/${rows.length}`);
}
