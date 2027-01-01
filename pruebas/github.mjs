// A fake GitHub for the scripts: the latest release, update.json and kiri.zip, signed with a key made for this run and
// thrown away. A driven kiri (`manejo`) goes there through KIRI_INTERNET and trusts that key through KIRI_UPDATE_KEY:
// no other build reads either. Used by maneja.mjs (`github {…}`) and by updates.mjs.
//   version, notes   of the release: the notes are signed in update.json, and the text of the release says something else
//   broken           "zip": what is served is not what was signed
//   slow             ms between the pieces of the zip, to see its progress
//   exe              the program that goes in the zip; without it, some bytes that are no program
import { execFileSync } from 'node:child_process'
import { generateKeyPairSync, randomBytes } from 'node:crypto'
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { join } from 'node:path'
import { plain, publicHex, signs } from '../repartir/signing.mjs'

export async function github(datos, { version = '0.6.0', notes = '', broken, slow = 0, exe } = {}) {
  const made = join(datos, 'release')
  mkdirSync(join(made, `kiri-${version}`), { recursive: true })
  const program = join(made, `kiri-${version}`, 'kiri.exe')
  if (exe) copyFileSync(exe, program)
  else writeFileSync(program, Buffer.concat([Buffer.from('MZ'), randomBytes(3_000_000)]))
  execFileSync(join(process.env.SystemRoot, 'System32', 'tar.exe'), ['-a', '-c', '-f', 'kiri.zip', `kiri-${version}`], { cwd: made })
  const zip = readFileSync(join(made, 'kiri.zip'))
  const { privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' })
  const update = JSON.stringify(signs(privateKey, zip, version, plain(notes)))
  const served = broken === 'zip' ? Buffer.from(zip).fill(0, 100, 200) : zip
  const download = name => `https://github.com/andersimon/kiri/releases/download/v${version}/${name}`
  const release = {
    tag_name: `v${version}`, draft: false, prerelease: false, body: 'Not signed: kiri does not show this.',
    assets: ['kiri.zip', 'update.json'].map(name => ({ name, browser_download_url: download(name) })),
  }
  const server = createServer((request, response) => {
    const path = request.url.split('?')[0]
    writeFileSync(join(datos, 'github.txt'), `${request.method} ${path} | ${request.headers['user-agent']}\n`, { flag: 'a' })
    if (path === '/api.github.com/repos/andersimon/kiri/releases/latest') {
      return response.end(JSON.stringify(release))
    }
    const name = path.split('/').pop()
    if (path.startsWith('/github.com/')) {
      return response.writeHead(302, { Location: `https://release-assets.githubusercontent.com/${name}?from=github` }).end()
    }
    const bytes = name === 'update.json' ? Buffer.from(update) : name === 'kiri.zip' ? served : null
    if (!path.startsWith('/release-assets.githubusercontent.com/') || !bytes) return response.writeHead(404).end()
    response.writeHead(200, { 'Content-Length': bytes.length })
    if (!slow || name !== 'kiri.zip') return response.end(bytes)
    const piece = Math.ceil(bytes.length / 40)
    let at = 0
    const next = () => {
      if (response.destroyed) return
      response.write(bytes.subarray(at, at + piece))
      at += piece
      if (at < bytes.length) setTimeout(next, slow)
      else response.end()
    }
    next()
  })
  await new Promise(listening => server.listen(0, '127.0.0.1', listening))
  server.unref()
  return { KIRI_INTERNET: `http://127.0.0.1:${server.address().port}`, KIRI_UPDATE_KEY: publicHex(privateKey) }
}
