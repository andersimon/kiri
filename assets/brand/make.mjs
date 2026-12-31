// Makes the Windows icon and the big PNG: node assets/brand/make.mjs
//
// TO PUT YOUR OWN MARK, put these files here, run this and build again. What is a PNG keeps its own colors:
//   icon.png       the app icon: square, 256 px or more, with transparency. It also is the mark inside the program and the
//                  one of the phone's page. Instead of it, icon.svg works too (any square SVG, in its own colors)
//   icon-small.png a simpler one, up to 24 pixels: square, 24 px or more. Or icon-small.svg. Optional
//   mark.png       the mark inside the program, when it is not the icon: square, 256 px or more. Optional. Without it or
//                  icon.png, a mark.svg works (a square SVG in one ink, as currentColor), and else the name is the mark
//   wordmark.svg   the name, on the start screen: any proportion, in currentColor
//   kiri-wordmark.svg   the same for the README, which changes with the light or dark theme of who reads it
// mark.png, icon.png and the wordmark are taken in when kiri is compiled: this is only needed for the icon of Windows.
//
// Nothing is ever enlarged: icon-512.png is only written from an SVG or a picture of 512 px or more, and else removed.
// A PNG is shrunk here, each new pixel the average of what it stands for; an SVG is painted by Edge, which every Windows
// has, at each size. Nothing to install.
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import zlib from 'node:zlib'
import { fileURLToPath, pathToFileURL } from 'node:url'

const HERE = path.dirname(fileURLToPath(import.meta.url))
const SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256, 512]
const at = name => path.join(HERE, name)
const first = (...names) => names.find(name => fs.existsSync(at(name)))
const source = first('icon.png', 'icon.svg')
if (!source) throw new Error('there is no icon.png nor icon.svg')
const small = first('icon-small.png', 'icon-small.svg')
const fileFor = side => (side <= 24 && small) || source

/** The pixels of a PNG, four bytes each and not premultiplied. */
function pixels(file, name) {
  if (file.toString('latin1', 1, 4) !== 'PNG') throw new Error(`${name} is not a PNG`)
  const [wide, high, depth, kind] = [file.readUInt32BE(16), file.readUInt32BE(20), file[24], file[25]]
  if (file[28]) throw new Error(`${name} is interlaced: save it without interlacing`)
  const channels = { 0: 1, 2: 3, 3: 1, 4: 2, 6: 4 }[kind]
  const chunks = { IDAT: [], PLTE: [], tRNS: [] }
  for (let from = 8; from < file.length; from += 12 + file.readUInt32BE(from)) chunks[file.toString('latin1', from + 4, from + 8)]?.push(file.subarray(from + 8, from + 8 + file.readUInt32BE(from)))
  const [palette, clear] = [Buffer.concat(chunks.PLTE), Buffer.concat(chunks.tRNS)]
  const raw = zlib.inflateSync(Buffer.concat(chunks.IDAT)), row = Math.ceil(wide * channels * depth / 8), step = Math.max(1, channels * depth >> 3)
  const lines = Buffer.alloc(row * high)
  for (let y = 0; y < high; y++) for (let x = 0; x < row; x++) {
    const left = x >= step ? lines[y * row + x - step] : 0, up = y ? lines[(y - 1) * row + x] : 0, both = x >= step && y ? lines[(y - 1) * row + x - step] : 0
    const guess = left + up - both, [a, b, c] = [left, up, both].map(one => Math.abs(guess - one))
    lines[y * row + x] = raw[y * (row + 1) + 1 + x] + [0, left, up, (left + up) >> 1, a <= b && a <= c ? left : b <= c ? up : both][raw[y * (row + 1)]]
  }
  const out = Buffer.alloc(wide * high * 4), most = (1 << depth) - 1, byte = value => Math.round(value * 255 / most)
  const sample = (y, n) => depth === 16 ? lines.readUInt16BE(y * row + n * 2) : (lines[y * row + (n * depth >> 3)] >> (8 - depth - (n * depth & 7))) & most
  for (let y = 0; y < high; y++) for (let x = 0; x < wide; x++) {
    const own = Array.from({ length: channels }, (_, c) => sample(y, x * channels + c))
    let rgba
    if (kind === 3) rgba = [...palette.subarray(own[0] * 3, own[0] * 3 + 3), clear[own[0]] ?? 255]
    else {
      const color = channels < 3 ? [own[0], own[0], own[0]] : own.slice(0, 3)
      // With no channel of its own for it, one color may be named as the transparent one.
      const gone = clear.length && color.every((value, c) => value === clear.readUInt16BE(kind ? c * 2 : 0))
      rgba = [...color.map(byte), kind === 4 || kind === 6 ? byte(own[channels - 1]) : gone ? 0 : 255]
    }
    out.set(rgba, (y * wide + x) * 4)
  }
  return { wide, high, out }
}

/** One of the pictures put here, which has to be square and no smaller than what is made from it. */
function picture(name, least) {
  const it = pixels(fs.readFileSync(at(name)), name)
  if (it.wide !== it.high) throw new Error(`${name} is ${it.wide} by ${it.high}: it has to be square`)
  if (it.wide < least) throw new Error(`${name} is ${it.wide} px: it has to be ${least} or more, as nothing is enlarged`)
  if (it.out.every((value, n) => n % 4 !== 3 || value === 255)) console.warn(`WARNING: ${name} has no transparency at all: it will show as a solid square`)
  return it
}

/** It at that side, each pixel the average of the area it stands for, the colors weighed by how much they cover: what is transparent leaves no fringe. */
function shrunk({ wide, out }, side) {
  const scale = wide / side
  // For each new pixel of a line, the old ones under it and how much of each.
  const spans = Array.from({ length: side }, (_, to) => {
    const [from, end, span] = [to * scale, (to + 1) * scale, []]
    for (let old = Math.floor(from); old < end && old < wide; old++) span.push([old, Math.min(end, old + 1) - Math.max(from, old)])
    return span
  })
  const result = Buffer.alloc(side * side * 4)
  for (let y = 0; y < side; y++) for (let x = 0; x < side; x++) {
    let [red, green, blue, alpha] = [0, 0, 0, 0]
    for (const [row, tall] of spans[y]) for (const [column, across] of spans[x]) {
      const from = (row * wide + column) * 4, weight = tall * across * out[from + 3]
      red += out[from] * weight
      green += out[from + 1] * weight
      blue += out[from + 2] * weight
      alpha += weight
    }
    const covers = Math.round(alpha / (scale * scale))
    if (covers) result.set([Math.round(red / alpha), Math.round(green / alpha), Math.round(blue / alpha), covers], (y * side + x) * 4)
  }
  return result
}

/** The SVGs at those sides, painted by Edge: all of them on one sheet, with nothing behind, one under the other. */
async function painted(sides) {
  if (!sides.length) return new Map()
  const corner = fs.mkdtempSync(path.join(os.tmpdir(), 'kiri-icon-'))
  const page = path.join(corner, 'icon.html')
  const tops = sides.map((_, ix) => sides.slice(0, ix).reduce((sum, side) => sum + side, 0))
  const [WIDE, HIGH] = [Math.max(...sides), sides.reduce((sum, side) => sum + side)]
  fs.writeFileSync(page, `<body style="margin:0">${sides.map((side, ix) =>
    `<img width="${side}" height="${side}" style="position:absolute;left:0;top:${tops[ix]}px" src="data:image/svg+xml;base64,${fs.readFileSync(at(fileFor(side))).toString('base64')}">`).join('')}`)
  const edge = ['ProgramFiles(x86)', 'ProgramFiles'].map(where => path.join(process.env[where] ?? '', 'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync)
  if (!edge) throw new Error('Edge is not where it usually is')
  const sheet = path.join(corner, 'sheet.png')
  // The window of a screenshot has a smallest width of its own: a narrow sheet is taken at least that wide.
  execFileSync(edge, ['--headless=new', '--disable-gpu', '--no-first-run', '--hide-scrollbars', '--force-device-scale-factor=1', '--default-background-color=00000000',
    `--user-data-dir=${path.join(corner, 'edge')}`, `--window-size=${Math.max(WIDE, 512)},${HIGH}`, `--screenshot=${sheet}`, pathToFileURL(page).href], { stdio: 'ignore' })
  for (let tries = 0; tries < 100 && !fs.existsSync(sheet); tries++) await new Promise(ok => setTimeout(ok, 100))
  await new Promise(ok => setTimeout(ok, 300))
  const { wide, high, out } = pixels(fs.readFileSync(sheet), 'the sheet of Edge')
  if (wide < WIDE || high < HIGH) throw new Error(`the sheet came out at ${wide} by ${high}`)
  const cuts = new Map(sides.map((side, ix) => {
    const cut = Buffer.concat(Array.from({ length: side }, (_, y) => out.subarray((tops[ix] + y) * wide * 4, (tops[ix] + y) * wide * 4 + side * 4)))
    if (cut.every(value => !value)) throw new Error(`nothing was painted at ${side}`)
    return [side, cut]
  }))
  try { fs.rmSync(corner, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }) } catch { /* Edge may still be letting go of it: it is in the temp folder. */ }
  return cuts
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
// The pictures there are, read and checked before anything is written.
const pictures = new Map()
if (source.endsWith('.png')) pictures.set(source, picture(source, 256))
if (small?.endsWith('.png')) pictures.set(small, picture(small, 24))
// The mark inside the program is taken in by the build as it is: only looked over here.
if (fs.existsSync(at('mark.png'))) picture('mark.png', 256)

const wanted = SIZES.filter(side => side <= (pictures.get(fileFor(side))?.wide ?? Infinity))
const drawn = await painted(wanted.filter(side => !pictures.has(fileFor(side))))
const pngs = new Map(wanted.map(side => [side, png(side, drawn.get(side) ?? shrunk(pictures.get(fileFor(side)), side))]))
if (pngs.has(512)) fs.writeFileSync(at('icon-512.png'), pngs.get(512))
else fs.rmSync(at('icon-512.png'), { force: true })

const sides = SIZES.filter(side => side <= 256), directory = Buffer.alloc(6 + 16 * sides.length)
directory.writeUInt16LE(1, 2)
directory.writeUInt16LE(sides.length, 4)
let from = directory.length
sides.forEach((side, ix) => {
  const entry = 6 + 16 * ix
  directory.set([side % 256, side % 256, 0, 0], entry)
  directory.writeUInt16LE(1, entry + 4)
  directory.writeUInt16LE(32, entry + 6)
  directory.writeUInt32LE(pngs.get(side).length, entry + 8)
  directory.writeUInt32LE(from, entry + 12)
  from += pngs.get(side).length
})
fs.writeFileSync(at('kiri.ico'), Buffer.concat([directory, ...sides.map(side => pngs.get(side))]))
console.log(`kiri.ico: ${sides.join(', ')} from ${source}${small ? `, up to 24 from ${small}` : ''}`)
console.log(pngs.has(512) ? 'icon-512.png written' : 'no icon-512.png: the picture is smaller than that')
