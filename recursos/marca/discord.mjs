// Lo que se ve en Discord: el lobo con la hebra por detrás, en movimiento. node discord.mjs <carpeta> <ffmpeg.exe>
//
// Dos dibujos: «trabaja», con el ojo abierto y dos luces corriendo, y «piensa», a media asta y casi en calma.
// Discord solo mueve las imágenes que están en internet: van en el repositorio público, y `src/discord.rs` da su
// dirección. Allí se ven a unos 80 píxeles, así que todo es grueso y hay poco.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { BLACK, CALM, FACES, WHITE, behind, brow, eye, head } from './wolf.mjs';

const AQUI = path.dirname(fileURLToPath(import.meta.url));
const [sale, ffmpeg] = process.argv.slice(2);
const LADO = 512, FILA = 10, FOTOS = 100, POR_SEGUNDO = 25;
const AZUL = '#2B66FF', CLARO = '#BBD0FF';
const VUELTA = 2 * Math.PI;
const n = x => +x.toFixed(2);

const COMO = {
  trabaja: { face: () => FACES.awake, parpadea: [.62], alto: 54, sube: 2, luces: 2, hebras: 5 },
  // It looks slowly from side to side, and stays a while on each.
  piensa: { face: t => { const x = Math.tanh(2.5 * Math.sin(VUELTA * t)); return { ...CALM, lift: .3, open: .7, x: .2 + 1.4 * x }; }, parpadea: [.3, .36], alto: 20, sube: 1, luces: 1, hebras: 3 },
};

function foto(como, ix, nombre) {
  const t = ix / FOTOS, id = `${nombre}${ix}`;
  // Todo da vueltas enteras, para que no se note dónde empieza.
  const altura = (h, x) => {
    const u = x / LADO, abre = .35 + .65 * Math.sin(Math.PI * u) ** 2;
    const lejos = (h - (como.hebras - 1) / 2) / como.hebras;
    return 352 + como.alto * abre * (Math.sin(VUELTA * (1.15 * u - como.sube * t) + lejos * 2.6) + .35 * Math.sin(VUELTA * (2.1 * u + t) + h * 1.7) + lejos * .9);
  };
  const traza = h => Array.from({ length: 33 }, (_, k) => k * LADO / 32).map((x, k) => `${k ? 'L' : 'M'}${x} ${n(altura(h, x))}`).join(' ');
  const azul = (como.hebras - 1) / 2;
  let hebras = '';
  for (let h = 0; h < como.hebras; h++)
    if (h !== azul) hebras += `<path d="${traza(h)}" stroke="#fff" stroke-opacity="${n(.34 - .07 * Math.abs(h - azul))}" stroke-width="5"/>`;
  const camino = traza(azul);
  hebras += `<path d="${camino}" stroke="${AZUL}" stroke-opacity="${nombre === 'trabaja' ? .95 : .7}" stroke-width="11"/>`;
  for (let luz = 0; luz < como.luces; luz++) {
    const donde = -160 + (LADO + 320) * ((t + luz / como.luces) % 1);
    hebras += `<linearGradient id="${id}l${luz}" gradientUnits="userSpaceOnUse" x1="${n(donde - 130)}" x2="${n(donde + 26)}" y1="0" y2="0"><stop offset="0" stop-color="${CLARO}" stop-opacity="0"/><stop offset=".86" stop-color="#fff"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></linearGradient><path d="${camino}" stroke="url(#${id}l${luz})" stroke-width="13"/>`;
  }
  // Cierra en dos fotos y abre en cuatro.
  const cierra = Math.max(...como.parpadea.map(cuando => { const va = ix - Math.round(cuando * FOTOS); return va < -2 || va > 4 ? 0 : va <= 0 ? 1 + va / 3 : 1 - va / 5; }));
  const face = { ...como.face(t), lids: 1 - cierra };
  return `<svg viewBox="0 0 ${LADO} ${LADO}" width="${LADO}" height="${LADO}"><rect width="100%" height="100%"/><g fill="none" stroke-linecap="round" stroke-linejoin="round">${hebras}</g>
<g transform="translate(52 34) scale(6.45)">${behind(BLACK)}${[...eye(face, WHITE), ...head(WHITE), brow(face, WHITE)].join('')}</g></svg>`;
}

const rincon = fs.mkdtempSync(path.join(os.tmpdir(), 'lup-discord-'));
const EDGE = 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe';
for (const [nombre, como] of Object.entries(COMO)) {
  const [hoja, png, gif] = [path.join(rincon, `${nombre}.html`), path.join(rincon, `${nombre}.png`), path.join(sale, `${nombre}.gif`)];
  fs.writeFileSync(hoja, `<style>*{margin:0}body{display:grid;grid-template-columns:repeat(${FILA},${LADO}px)}svg{display:block}</style>${Array.from({ length: FOTOS }, (_, ix) => foto(como, ix, nombre)).join('')}`);
  execFileSync(EDGE, ['--headless=new', '--disable-gpu', '--hide-scrollbars', '--no-first-run', '--force-device-scale-factor=1', `--user-data-dir=${path.join(rincon, 'perfil')}`,
    `--window-size=${LADO * FILA},${LADO * FOTOS / FILA}`, `--screenshot=${png}`, `file:///${hoja.replaceAll('\\', '/')}`], { stdio: 'ignore' });
  execFileSync(ffmpeg, ['-y', '-v', 'error', '-i', png, '-filter_complex',
    `untile=${FILA}x${FOTOS / FILA},setpts=N/${POR_SEGUNDO}/TB,split[a][b];[a]palettegen=max_colors=96:stats_mode=full[p];[b][p]paletteuse=dither=none:diff_mode=rectangle`,
    '-r', String(POR_SEGUNDO), '-loop', '0', gif]);
  console.log(`${gif}: ${(fs.statSync(gif).size / 1024).toFixed(0)} KB`);
}
