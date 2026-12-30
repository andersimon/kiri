// Updates the GitHub page that lives in this same repository: the README and its pictures.
//
//   node repartir/para-github.mjs "what changes"
//
// The zip is not committed: `node repartir/hacer.mjs` leaves it in repartir/salida/Lup.zip, and a person attaches it to
// the GitHub release of that version, named Lup.zip, which is where the download link of the README points.
//
// Firma con el correo que da GitHub para no enseñar el de verdad. Subirlo lo hace una persona.
import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync, readFileSync } from 'node:fs'
import { userInfo } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const QUIEN = 'imdaricky'
const CORREO = '351650658+imdaricky@users.noreply.github.com'
const aqui = dirname(fileURLToPath(import.meta.url))
const sitio = dirname(aqui)
// En hora universal: la de aquí también dice algo de quien lo sube.
const git = (carpeta, ...orden) => execFileSync('git', ['-C', carpeta, ...orden], { encoding: 'utf8', env: { ...process.env, TZ: 'UTC' } }).trim()

const van = ['README.md', 'lup.png', 'lup-hilos.png', 'lup-editor.png', 'lup-comparar.png', 'discord/trabaja.gif', 'discord/piensa.gif']
mkdirSync(join(sitio, 'discord'), { recursive: true })
for (const cual of van) copyFileSync(join(aqui, cual), join(sitio, cual))

// Ni el nombre de usuario de este ordenador ni el correo de quien lo sube. En el programa ya lo mira hacer.mjs.
const suyo = (que) => { try { return git(aqui, 'config', '--global', que) } catch { return '' } }
const prohibido = [userInfo().username, suyo('user.email')].filter(Boolean)
for (const cual of van) {
  const dentro = readFileSync(join(sitio, cual)).toString('latin1').toLowerCase()
  const sale = prohibido.find((que) => dentro.includes(que.toLowerCase()))
  if (sale) throw new Error(`en ${cual} sale «${sale}»`)
}

git(sitio, 'config', 'user.name', QUIEN)
git(sitio, 'config', 'user.email', CORREO)
git(sitio, 'add', '--all')
if (git(sitio, 'status', '--porcelain')) git(sitio, 'commit', '--quiet', '-m', process.argv[2] ?? 'Lup')
console.log(git(sitio, 'log', '-1', '--stat', '--format=%h %an <%ae>%n%s'))
