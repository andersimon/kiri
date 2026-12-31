// Makes the Windows icon and the PNG from icon.svg: node assets/brand/make.mjs
//
// TO PUT YOUR OWN MARK, change these files, keep their names, run this and build again:
//   icon.svg       the app icon: any square SVG, in its own colors. With an icon-small.svg beside it, that one is used
//                  up to 24 pixels
//   mark.svg       the small mark inside the program: a square SVG in one ink, written as currentColor
//   wordmark.svg   the name, on the start screen: any proportion, in currentColor
//   kiri-wordmark.svg   the same for the README, which changes with the light or dark theme of who reads it
//
// Edge, which every Windows has, paints each size. Nothing to install.
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import zlib from 'node:zlib'
import { fileURLToPath, pathToFileURL } from 'node:url'

const HERE = path.dirname(fileURLToPath(import.meta.url))
const SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256, 512]
const small = path.join(HERE, 'icon-small.svg')
const drawing = side => fs.readFileSync(side <= 24 && fs.existsSync(small) ? small : path.join(HERE, 'icon.svg'), 'utf8')

const corner = fs.mkdtempSync(path.join(os.tmpdir(), 'kiri-icon-'))
const page = path.join(corner, 'icon.html')
// All the sizes on one sheet, with nothing behind, one under the other.
const tops = SIZES.map((_, ix) => SIZES.slice(0, ix).reduce((sum, side) => sum + side, 0))
const [WIDE, HIGH] = [Math.max(...SIZES), SIZES.reduce((sum, side) => sum + side)]
fs.writeFileSync(page, `<body style="margin:0">${SIZES.map((side, ix) =>
  `<img width="${side}" height="${side}" style="position:absolute;left:0;top:${tops[ix]}px" src="data:image/svg+xml;base64,${Buffer.from(drawing(side)).toString('base64')}">`).join('')}`)
const edge = ['ProgramFiles(x86)', 'ProgramFiles'].map(at => path.join(process.env[at] ?? '', 'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync)
if (!edge) throw new Error('Edge is not where it usually is')
const sheet = path.join(corner, 'sheet.png')
execFileSync(edge, ['--headless=new', '--disable-gpu', '--no-first-run', '--hide-scrollbars', '--force-device-scale-factor=1', '--default-background-color=00000000',
  `--user-data-dir=${path.join(corner, 'edge')}`, `--window-size=${WIDE},${HIGH}`, `--screenshot=${sheet}`, pathToFileURL(page).href], { stdio: 'ignore' })
for (let tries = 0; tries < 100 && !fs.existsSync(sheet); tries++) await new Promise(ok => setTimeout(ok, 100))
await new Promise(ok => setTimeout(ok, 300))

/** The pixels of a PNG of 8 bits with transparency, which is what Edge writes. */
function pixels(file) {
  const [wide, high] = [file.readUInt32BE(16), file.readUInt32BE(20)]
  if (file[24] !== 8 || file[25] !== 6) throw new Error('Edge wrote another kind of PNG')
  const parts = []
  for (let at = 8; at < file.length; at += 12 + file.readUInt32BE(at)) if (file.toString('latin1', at + 4, at + 8) === 'IDAT') parts.push(file.subarray(at + 8, at + 8 + file.readUInt32BE(at)))
  const raw = zlib.inflateSync(Buffer.concat(parts)), row = wide * 4, out = Buffer.alloc(row * high)
  for (let y = 0; y < high; y++) for (let x = 0; x < row; x++) {
    const left = x > 3 ? out[y * row + x - 4] : 0, up = y ? out[(y - 1) * row + x] : 0, both = x > 3 && y ? out[(y - 1) * row + x - 4] : 0
    const guess = left + up - both, [a, b, c] = [left, up, both].map(one => Math.abs(guess - one))
    out[y * row + x] = raw[y * (row + 1) + 1 + x] + [0, left, up, (left + up) >> 1, a <= b && a <= c ? left : b <= c ? up : both][raw[y * (row + 1)]]
  }
  return { wide, high, out }
}
function png(side, rgba) {
  const chunk = (kind, data) => {
    const body = Buffer.concat([Buffer.from(kind), data]), [size, crc] = [Buffer.alloc(4), Buffer.alloc(4)]
    size.writeUInt32BE(data.length)
    crc.writeUInt32BE(zlib.crc32(body))
    return Buffer.concat([size, body, crc])
  }
  const head = Buffer.alloc(13)
  head.writeUInt32BE(side, 0)
  head.writeUInt32BE(side, 4)
  head.set([8, 6, 0, 0, 0], 8)
  const rows = Array.from({ length: side }, (_, y) => [Buffer.from([0]), rgba.subarray(y * side * 4, (y + 1) * side * 4)]).flat()
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', head), chunk('IDAT', zlib.deflateSync(Buffer.concat(rows), { level: 9 })), chunk('IEND', Buffer.alloc(0))])
}
const { wide, high, out } = pixels(fs.readFileSync(sheet))
if (wide < WIDE || high < HIGH) throw new Error(`the sheet came out at ${wide} by ${high}`)
const pngs = SIZES.map((side, ix) => {
  const cut = Buffer.concat(Array.from({ length: side }, (_, y) => out.subarray((tops[ix] + y) * wide * 4, (tops[ix] + y) * wide * 4 + side * 4)))
  if (cut.every(byte => !byte)) throw new Error(`nothing was painted at ${side}`)
  return png(side, cut)
})
fs.writeFileSync(path.join(HERE, 'icon-512.png'), pngs.pop())
const sides = SIZES.slice(0, -1), directory = Buffer.alloc(6 + 16 * sides.length)
directory.writeUInt16LE(1, 2)
directory.writeUInt16LE(sides.length, 4)
let from = directory.length
sides.forEach((side, ix) => {
  const at = 6 + 16 * ix
  directory.set([side % 256, side % 256, 0, 0], at)
  directory.writeUInt16LE(1, at + 4)
  directory.writeUInt16LE(32, at + 6)
  directory.writeUInt32LE(pngs[ix].length, at + 8)
  directory.writeUInt32LE(from, at + 12)
  from += pngs[ix].length
})
fs.writeFileSync(path.join(HERE, 'kiri.ico'), Buffer.concat([directory, ...pngs]))
try { fs.rmSync(corner, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }) } catch { /* Edge may still be letting go of it: it is in the temp folder. */ }
console.log(`kiri.ico: ${sides.join(', ')}`)
