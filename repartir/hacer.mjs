// Makes what somebody else downloads: repartir/salida/kiri.zip, with a folder kiri-<version> that holds the program, how to
// open it and the licenses.
//
//   ./poner-al-dia.sh && node repartir/hacer.mjs
//
// It does nothing if the program has the studio in it, which is not given out, or the user name of this computer, which
// would go in every copy.
import { execFileSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { homedir, userInfo } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const HERE = dirname(fileURLToPath(import.meta.url))
const ROOT = dirname(HERE)
const stop = (why) => {
  console.error(why)
  process.exit(1)
}

const program = readFileSync(join(ROOT, 'kiri.exe'))
const has = (text) => ['latin1', 'utf16le'].some((encoding) => program.includes(Buffer.from(text, encoding)))

// Addresses that only the code in src/studio has. Texts in locales/ go in both builds, so they tell nothing apart.
const STUDIO_ONLY = [
  'https://queue.fal.run',
  'https://api.runware.ai/v1',
  'https://api.runpod.io/v2',
  'https://api.dev.pika.art',
  'https://api.replicate.com/v1',
  'https://api.kie.ai',
]
const studio = STUDIO_ONLY.filter(has)
if (studio.length) stop(`kiri.exe has the studio in it (${studio.join(', ')}). Build it with ./poner-al-dia.sh, without features.`)

const user = userInfo().username
if (has(`\\${user}\\`) || has(`/${user}/`)) {
  stop(`The user name "${user}" is inside kiri.exe. Build it with ./poner-al-dia.sh, which takes the paths out.`)
}

const cargo = join(homedir(), '.cargo', 'bin', 'cargo.exe')
const ofCargo = (...args) => execFileSync(cargo, args, { cwd: ROOT, encoding: 'utf8', maxBuffer: 1 << 28 })

// The pieces that really go inside: neither those of other systems nor those only needed to compile.
const inside = new Set(
  ofCargo('tree', '--offline', '--locked', '-e', 'normal', '--target', 'x86_64-pc-windows-msvc', '--prefix', 'none', '--format', '{p}')
    .split(/\r?\n/)
    .map((line) => line.match(/^(\S+) v(\S+)/)?.slice(1).join(' '))
    .filter(Boolean),
)
const { packages } = JSON.parse(ofCargo('metadata', '--offline', '--locked', '--filter-platform', 'x86_64-pc-windows-msvc', '--format-version', '1'))
const pieces = packages.filter((piece) => piece.source && inside.has(`${piece.name} ${piece.version}`))

const IS_LICENSE = /^(licen[cs]e|copying|unlicense|copyright|notice)/i
const read = (...path) => readFileSync(join(...path), 'utf8').replace(/\r\n/g, '\n').trim()
/** The comment that opens a source file, if it is a license. */
const fromCode = (path) => {
  if (!existsSync(path)) return
  const comment = read(path).match(/^\s*\/\*([\s\S]*?)\*\//)?.[1]
  if (/copyright/i.test(comment) && /permission/i.test(comment)) return comment.replace(/^\s*\* ?/gm, '').trim()
}
const texts = new Map()
const without = []
for (const piece of pieces) {
  const folder = dirname(piece.manifest_path)
  const files = readdirSync(folder).filter((name) => IS_LICENSE.test(name) && statSync(join(folder, name)).isFile())
  const who = `${piece.name} ${piece.version} (${piece.license ?? 'see the text'})`
  if (!files.length) {
    // Some have it written at the top of the code. For the rest it is said whose they are.
    const theirs = fromCode(join(folder, 'src', 'lib.rs'))
    const authors = piece.authors.map((author) => author.replace(/\s*<.*>/, '')).join(', ')
    if (theirs) texts.set(theirs, [...(texts.get(theirs) ?? []), who])
    else without.push([who, authors, piece.repository].filter(Boolean).join(', '))
  }
  for (const name of files) {
    const text = read(folder, name)
    texts.set(text, [...(texts.get(text) ?? []), who])
  }
}

// From THIRD-PARTY.md goes the table, the logos, Lup and the brand: all that is between these two headings.
const third = read(ROOT, 'THIRD-PARTY.md')
const from = third.indexOf('## The main ones')
const to = third.indexOf('## To compile it')
if (from < 0 || to < from) stop('THIRD-PARTY.md no longer has the headings "## The main ones" and "## To compile it".')

const fonts = readdirSync(join(ROOT, 'recursos', 'letras')).filter((name) => /OFL|LICEN/i.test(name))
// Those the phone page carries: each in its folder, with its license beside it.
const page = join(ROOT, 'recursos', 'movil')
const ofPage = readdirSync(page).filter((name) => existsSync(join(page, name, 'LICENSE')))
const rule = '\n\n' + '='.repeat(100) + '\n\n'
const licenses = [
  'Licenses of what is inside kiri. kiri\'s own license and notice are in the files LICENSE and NOTICE.',
  third.slice(from, to).trim(),
  `Logos: Lobe Icons\n\n${read(ROOT, 'recursos', 'logos', 'LobeIcons-MIT.txt')}`,
  ...fonts.map((name) => `Font: ${name}\n\n${read(ROOT, 'recursos', 'letras', name)}`),
  ...ofPage.map((name) => `In the phone page: ${name}\n\n${read(page, name, 'LICENSE')}`),
  ...[...texts].map(([text, who]) => `${[...new Set(who)].join('\n')}\n\n${text}`),
  `Pieces whose download does not include the text; the text of their license, above, applies:\n\n${without.join('\n')}`,
].join(rule)

const version = packages.find((piece) => piece.name === 'kiri').version
const name = `kiri-${version}`
const out = join(HERE, 'salida')
const folder = join(out, name)
rmSync(folder, { recursive: true, force: true })
mkdirSync(folder, { recursive: true })
/** Written with the line ends of Windows. */
const write = (file, text) => writeFileSync(join(folder, file), text.replace(/\r?\n/g, '\r\n'))
copyFileSync(join(ROOT, 'kiri.exe'), join(folder, 'kiri.exe'))
write('README.txt', '\ufeff' + read(HERE, 'README.txt'))
write('THIRD-PARTY.txt', '\ufeff' + licenses)
copyFileSync(join(ROOT, 'LICENSE'), join(folder, 'LICENSE'))
copyFileSync(join(ROOT, 'NOTICE'), join(folder, 'NOTICE'))
const zip = join(out, 'kiri.zip')
rmSync(zip, { force: true })
execFileSync(join(process.env.SystemRoot, 'System32', 'tar.exe'), ['-a', '-c', '-f', zip, name], { cwd: out })
if (!existsSync(zip)) stop('The zip was not made.')
console.log(`${zip}: ${(statSync(zip).size / 1e6).toFixed(1)} MB, ${pieces.length} pieces, ${texts.size} license texts, ${without.length} without text`)
for (const who of without) console.log(`  without text: ${who}`)
