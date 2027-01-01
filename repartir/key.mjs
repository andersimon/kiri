// The key that signs kiri's releases (repartir/signing.mjs). The owner's, on the owner's computer.
//
//   node repartir/key.mjs new               makes it, once: the private half in the Windows Credential Manager, the public
//                                           half in src/updates/public.key, which is then committed
//   node repartir/key.mjs backup <file>     writes it to a file, locked with a passphrase typed here: keep it somewhere else
//   node repartir/key.mjs restore <file>    brings it back, on this computer or another
//
// Without the key, or with another one, the releases that follow are not offered to any kiri already out there: they would
// have to be downloaded by hand. So make the backup as soon as the key is made.
import { createCipheriv, createDecipheriv, createPrivateKey, generateKeyPairSync, randomBytes, scryptSync } from 'node:crypto'
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { embedded, keepsKey, publicHex, readsKey, writesPublic } from './signing.mjs'

const stop = why => {
  console.error(why)
  process.exit(1)
}

/** What is typed, without being shown. Piped in, one line for each question. */
let piped
function asks(question) {
  process.stdout.write(question)
  if (!process.stdin.isTTY) {
    piped ??= readFileSync(0, 'utf8').split(/\r?\n/)
    process.stdout.write('\n')
    return Promise.resolve(piped.shift() ?? '')
  }
  return new Promise(done => {
    let typed = ''
    const hears = text => {
      for (const letter of text) {
        if (letter === '\r' || letter === '\n') {
          process.stdin.off('data', hears).setRawMode(false).pause()
          process.stdout.write('\n')
          return done(typed)
        }
        if (letter === '\u0003') process.exit(1)
        typed = letter === '\b' || letter === '\u007f' ? typed.slice(0, -1) : typed + letter
      }
    }
    process.stdin.setRawMode(true)
    process.stdin.setEncoding('utf8').on('data', hears).resume()
  })
}

// Slow on purpose, so that a stolen backup cannot be opened by trying passphrases one after another.
const SLOW = { N: 2 ** 17, r: 8, p: 1, maxmem: 256 << 20 }
const locks = (passphrase, salt, how) => scryptSync(passphrase.normalize('NFC'), salt, 32, how)

const [what, file] = process.argv.slice(2)
if (what === 'new') {
  if (readsKey()) stop('This computer has a signing key already. It is made once: nothing was changed.')
  if (embedded()) {
    stop('src/updates/public.key already has a key, and this computer does not hold its private half.\n'
      + 'Bring it back with: node repartir/key.mjs restore <file>')
  }
  const { privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' })
  keepsKey(privateKey)
  if (publicHex(readsKey()) !== publicHex(privateKey)) stop('The key did not stay in the Credential Manager.')
  writesPublic(publicHex(privateKey))
  console.log('Done. The private half is in the Windows Credential Manager; the public half, in src/updates/public.key.')
  console.log('Now: node repartir/key.mjs backup <file>, and commit src/updates/public.key.')
} else if (what === 'backup' && file) {
  const key = readsKey() ?? stop('This computer has no signing key: node repartir/key.mjs new')
  if (existsSync(file)) stop(`${file} is there already. Choose another name.`)
  const passphrase = await asks('Passphrase for the backup (12 letters or more): ')
  if (passphrase.length < 12) stop('Too short: nothing was written.')
  if (await asks('The same again: ') !== passphrase) stop('They are not the same: nothing was written.')
  const [salt, iv] = [randomBytes(16), randomBytes(12)]
  const locked = createCipheriv('aes-256-gcm', locks(passphrase, salt, SLOW), iv)
  const data = Buffer.concat([locked.update(key.export({ format: 'der', type: 'pkcs8' })), locked.final()])
  const [N, r, p] = [SLOW.N, SLOW.r, SLOW.p]
  const [text_salt, text_iv, tag, text_data] = [salt, iv, locked.getAuthTag(), data].map(part => part.toString('base64'))
  const backup = { what: 'kiri update key', scrypt: { N, r, p }, salt: text_salt, iv: text_iv, tag, data: text_data }
  writeFileSync(file, `${JSON.stringify(backup, null, 2)}\n`, { flag: 'wx' })
  console.log(`Written to ${file}. Keep it away from this computer, and the passphrase apart from it.`)
} else if (what === 'restore' && file) {
  const backup = JSON.parse(readFileSync(file, 'utf8'))
  if (backup.what !== 'kiri update key') stop(`${file} is not a backup of kiri's key.`)
  const passphrase = await asks('Passphrase of the backup: ')
  const bytes = name => Buffer.from(backup[name], 'base64')
  let key
  try {
    const open = createDecipheriv('aes-256-gcm', locks(passphrase, bytes('salt'), { ...SLOW, ...backup.scrypt }), bytes('iv'))
    open.setAuthTag(bytes('tag'))
    const der = Buffer.concat([open.update(bytes('data')), open.final()])
    key = createPrivateKey({ key: der, format: 'der', type: 'pkcs8' })
  } catch {
    stop('That passphrase does not open it, or the file is damaged.')
  }
  const inside = embedded()
  if (inside && inside !== publicHex(key)) stop('This backup is of another key than the one in src/updates/public.key.')
  const kept = readsKey()
  if (kept && publicHex(kept) !== publicHex(key)) stop('This computer holds another signing key: nothing was changed.')
  keepsKey(key)
  writesPublic(publicHex(key))
  console.log('The key is back in the Windows Credential Manager.')
} else {
  stop('node repartir/key.mjs new | backup <file> | restore <file>')
}
