// Un ordenador de mentira en el que probar a conectar una IA: con las que se digan, y sin tocar las de verdad.
//
//   cuentas {"puestas":["agy"],"dentro":["agy"],"nuevas":["Google.AntigravityCLI"],"viejas":["agy"],"npm":true}
//
// `puestas` son las instaladas; `dentro`, en las que ya se ha entrado; `nuevas`, de cuáles hay una más nueva, con el nombre
// que les da winget, y `viejas`, las que aún no saben hablar con kiri. Instalar, entrar y poner al día lo hacen los
// programas de `ia-de-mentira/`: cambian esos archivos y nada más.
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const LANZA = quien => `@"%KIRI_NODE%" "%KIRI_FALSAS%\\${quien === 'claude' ? 'claude\\claude.mjs"' : `ia.mjs" ${quien}`} %*\r\n`
const PONE = que => `@"%KIRI_NODE%" "%KIRI_FALSAS%\\pone.mjs" ${que} %*\r\n`

/** Lo que hay que añadir al entorno de kiri. */
export function cuentas(datos, falsas, { puestas = [], dentro = [], nuevas = [], viejas = [], npm = false }) {
  const sitio = join(datos, 'cuentas')
  for (const carpeta of ['puestas', 'dentro', 'nuevas', 'viejas', 'casa']) mkdirSync(join(sitio, carpeta), { recursive: true })
  for (const quien of puestas) pon(sitio, quien)
  for (const [clase, cuales] of Object.entries({ dentro, nuevas, viejas })) {
    for (const cual of cuales) writeFileSync(join(sitio, clase, cual), '')
  }
  if (npm) writeFileSync(join(sitio, 'puestas', 'npm.cmd'), PONE('npm'))
  writeFileSync(join(sitio, 'winget.cmd'), PONE('winget'))
  return {
    KIRI_CUENTAS: sitio,
    KIRI_FALSAS: falsas,
    KIRI_NODE: process.execPath,
    KIRI_SITIOS: join(sitio, 'puestas'),
    KIRI_WINGET: join(sitio, 'winget.cmd'),
    USERPROFILE: join(sitio, 'casa'),
  }
}

export const pon = (sitio, quien) => writeFileSync(join(sitio, 'puestas', `${quien}.cmd`), LANZA(quien))
