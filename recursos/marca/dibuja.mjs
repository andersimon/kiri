// Draws Lup's wolf and makes the icon: node dibuja.mjs [sheet.html]
//
// The shapes and the faces are in `wolf.mjs`. It was chosen by the owner among drafts of an image generator, and is
// traced here in clean curves. On white it is the same drawing, in black. The earlier wolves are in `aparcado/`.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { BLACK as NEGRO, WHITE as BLANCO, FACES, big, head, small } from './wolf.mjs';

const CARPETA = path.dirname(fileURLToPath(import.meta.url));
const n = x => +x.toFixed(2);

const svg = dentro => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" role="img" aria-label="Lup">\n${dentro.map(d => `  ${d}\n`).join('')}</svg>\n`;
const ficha = (dentro, escala) => svg([
  '<rect width="64" height="64" rx="14.8"/>',
  `<g transform="translate(${n(32 - 32 * escala)} ${n(32 - 32 * escala)}) scale(${escala})">`,
  ...dentro.map(d => `  ${d}`),
  '</g>',
]);
const salen = { 'lup': ficha(big(FACES.calm, BLANCO), .8), 'lup-pequeno': ficha(small(FACES.calm, BLANCO), .92) };
for (const [hora, tinta] of [['noche', BLANCO], ['dia', NEGRO]]) {
  salen[hora] = svg(big(FACES.calm, tinta));
  salen[`${hora}-atento`] = svg(big(FACES.awake, tinta));
  salen[`${hora}-asomado`] = svg(head(tinta));
  salen[`${hora}-pequeno`] = svg(small(FACES.calm, tinta));
  salen[`${hora}-pequeno-atento`] = svg(small(FACES.awake, tinta));
}
for (const [nombre, dibujo] of Object.entries(salen)) fs.writeFileSync(path.join(CARPETA, `${nombre}.svg`), dibujo);

// The Windows icon: Edge paints each size and they are put together here.
const TAMANOS = [16, 20, 24, 32, 40, 48, 64, 128, 256];
const de = lado => salen[lado <= 32 ? 'lup-pequeno' : 'lup'].replace('<svg ', `<svg width="${lado}" height="${lado}" `);
const rincon = fs.mkdtempSync(path.join(os.tmpdir(), 'lup-icono-'));
const pagina = path.join(rincon, 'icono.html');
fs.writeFileSync(pagina, `<pre id="sale"></pre><script>
const svgs=${JSON.stringify(TAMANOS.map(de))}, sale=document.getElementById('sale'); let faltan=svgs.length; const png=[];
svgs.forEach((s,ix)=>{const i=new Image(); i.onload=()=>{const l=document.createElement('canvas'); l.width=i.width; l.height=i.height;
l.getContext('2d').drawImage(i,0,0); png[ix]=l.toDataURL('image/png').split(',')[1]; if(!--faltan) sale.textContent='['+png.map(p=>'"'+p+'"')+']';};
i.src='data:image/svg+xml;utf8,'+encodeURIComponent(s);});</script>`);
const EDGE = 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe';
const dicho = execFileSync(EDGE, ['--headless=new', '--disable-gpu', '--no-first-run', `--user-data-dir=${path.join(rincon, 'perfil')}`,
  '--virtual-time-budget=5000', '--dump-dom', `file:///${pagina.replaceAll('\\', '/')}`], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], maxBuffer: 1 << 26 });
const pngs = JSON.parse(dicho.match(/<pre id="sale">(\[.*?\])<\/pre>/s)[1].replaceAll('&quot;', '"')).map(p => Buffer.from(p, 'base64'));
const indice = Buffer.alloc(6 + 16 * pngs.length);
indice.writeUInt16LE(1, 2);
indice.writeUInt16LE(pngs.length, 4);
let sitio = indice.length;
pngs.forEach((png, ix) => {
  const en = 6 + 16 * ix, lado = TAMANOS[ix] % 256;
  indice.set([lado, lado, 0, 0], en);
  indice.writeUInt16LE(1, en + 4);
  indice.writeUInt16LE(32, en + 6);
  indice.writeUInt32LE(png.length, en + 8);
  indice.writeUInt32LE(sitio, en + 12);
  sitio += png.length;
});
fs.writeFileSync(path.join(CARPETA, 'lup.ico'), Buffer.concat([indice, ...pngs]));

// A sheet to look at it: sizes, backgrounds, no colour, upside down, blurred and peeking over the typing box.
if (process.argv[2]) {
  const a = (nombre, lado, mas = '') => salen[nombre].replace('<svg ', `<svg width="${lado}" height="${lado}" ${mas} `);
  let h = '<style>body{margin:0}div{display:flex;gap:16px;align-items:center;padding:12px 20px}.m{position:relative;height:150px;padding:0;display:block;overflow:hidden}.m .c{position:absolute;left:30px;right:30px;top:80px;height:54px;border-radius:11px}.m svg{position:absolute}</style>';
  for (const fondo of ['#1c1c1c', '#eef1f5'])
    h += `<div style="background:${fondo}">${[16, 20, 24, 32].map(l => a('lup-pequeno', l)).join('')}${[48, 64, 230].map(l => a('lup', l)).join('')}<span style="filter:grayscale(1)">${a('lup', 72)}</span><span style="transform:rotate(180deg)">${a('lup', 72)}</span><span style="filter:blur(4px)">${a('lup', 72)}</span></div>`;
  for (const [fondo, hora] of [[NEGRO, 'noche'], [BLANCO, 'dia']])
    h += `<div style="background:${fondo}">${a(`${hora}-pequeno`, 18)}${a(`${hora}-pequeno`, 24)}${a(`${hora}-pequeno-atento`, 24)}${a(hora, 40)}${a(hora, 72)}${a(`${hora}-atento`, 72)}${a(hora, 200)}${a(`${hora}-atento`, 200)}</div>`;
  for (const [fondo, caja, linea, hora] of [[NEGRO, '#0B0B0B', '#3d3d3d', 'noche'], [BLANCO, BLANCO, '#b4b4b4', 'dia']])
    h += `<div class="m" style="background:${fondo}">${a(hora, 92, `style="left:380px;top:${80 - 92 * .66}px"`)}${a(`${hora}-atento`, 92, `style="left:560px;top:${80 - 92 * .72}px"`)}<span class="c" style="background:${caja};border:1px solid ${linea}"></span></div>`;
  fs.writeFileSync(process.argv[2], h);
}
