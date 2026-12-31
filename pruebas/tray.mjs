// What a script that closes kiri without stopping the AIs checks, as `sigue tray.mjs <what>`. Only the kiri the script
// opened is looked at or told anything. A driven kiri writes in `tray.log` the icon and notifications it would show.
//
//   hidden            the window is out of sight, the small one stands for it, and the log has the icon
//   visible           the window is in sight again, with no icon
//   place | same-place   writes down where the window is | it is still there, at the same size
//   log <text> [n]    waits until the log says that n times
//   count <n> <text>  the log says that n times, no more
//   show-log          writes what the log says and empties it
//   second            a second start of kiri: it leaves by itself and the first one shows
//   open | quit       the icon is clicked | "Quit" is chosen in its menu
//   click <thread>    the notification of that thread is clicked
//   tree [none]       writes down every program kiri has opened: there are some, or with `none` there are none
//   gone              all of those have ended, and so has kiri
//   survives <text>   once kiri has gone, some of those whose command line says that are still running
//   ended <text>      none of those whose command line says that are
//   sweep <text>      ends those of them that do, so that a test leaves nothing behind
//   background <text>  those consoles are as in a minimised Windows Terminal
//   none <label>      there is nothing with that label in the window
//   left-by-person    what kiri wrote down says that the person closed it: nothing goes on by itself next time
//   cpu <ms>          how much processor kiri takes in that long
//   menu | explorer   the real icon (KIRI_TRAY_ICON): its menu is read | Explorer starts again
//   icon yes|no       whether Explorer has the real icon on the screen
//   shutdown          Windows ends the session: kiri goes, and it was not the person who closed it
import { execFile, spawn } from 'node:child_process'
import { existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const script = fileURLToPath(new URL('tray.ps1', import.meta.url))
const WM_COMMAND = 0x111, ON_ICON = 0x8001, CLICKED = 0x8003, NIN_SELECT = 0x400, QUIT = 2

export default async function ({ args, datos, sitio, entorno, kiri, abierto, pausa, manda }) {
  const [what, ...rest] = args
  const id = kiri()
  const windows = (action, ...more) => new Promise(done => execFile('powershell.exe',
    ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', script, '-id', String(id), '-do', action, ...more],
    (error, out, err) => done(`${out}${err}${error && !out && !err ? error.message : ''}`.trim())))
  const post = (message, w = 0, l = 0) => windows('post', '-message', String(message), '-w', String(w), '-l', String(l))
  const log = () => existsSync(join(datos, 'tray.log')) ? readFileSync(join(datos, 'tray.log'), 'utf8') : ''
  const check = (good, said) => {
    console.log(good ? 'Good:' : 'MAL:', what, rest.join(' '), '→', said)
    if (!good) process.exitCode = 1
  }
  const until = async (is, tries = 100) => {
    for (let n = 0; n < tries && !is(); n++) await pausa(200)
    return is()
  }

  if (what === 'hidden' || what === 'visible') {
    await pausa(600)
    const said = await windows('windows')
    const hidden = what === 'hidden'
    check(abierto() && said === (hidden ? 'main=False tray=True asked=tray' : 'main=True tray=False asked=main'), said)
  } else if (what === 'place') {
    writeFileSync(join(datos, 'place.txt'), await windows('place'))
  } else if (what === 'same-place') {
    const [before, now] = [readFileSync(join(datos, 'place.txt'), 'utf8'), await windows('place')]
    check(before === now && now.startsWith('place='), `${before}, ${now}`)
  } else if (what === 'log') {
    const times = Number(rest.at(-1)) || 0
    const text = (times ? rest.slice(0, -1) : rest).join(' ')
    const count = () => log().split(text).length - 1
    await until(() => count() >= (times || 1), 200)
    check(count() >= (times || 1), `${count()} times`)
  } else if (what === 'count') {
    const found = log().split(rest.slice(1).join(' ')).length - 1
    check(found === Number(rest[0]), `${found} times`)
  } else if (what === 'show-log') {
    console.log(`tray.log:\n${log()}---`)
    rmSync(join(datos, 'tray.log'), { force: true })
  } else if (what === 'second') {
    const env = { ...entorno, KIRI_DATOS: datos }
    const second = spawn(join(sitio, 'kiri-prueba.exe'), [], { cwd: sitio, env, stdio: 'ignore' })
    const code = await new Promise(done => {
      second.on('exit', done)
      setTimeout(() => { second.kill(); done('still running') }, 10_000).unref()
    })
    check(code === 0, `the second one left with ${code}`)
  } else if (what === 'open') {
    await post(ON_ICON, 0, NIN_SELECT)
  } else if (what === 'quit') {
    await post(WM_COMMAND, QUIT)
  } else if (what === 'click') {
    await post(CLICKED, Number(rest[0]))
  } else if (what === 'tree') {
    const said = await windows('tree', '-file', join(datos, 'tree.json'))
    check((said.length === 0) === (rest[0] === 'none'), said)
  } else if (what === 'gone') {
    await until(() => !abierto(), 50)
    await pausa(1500)
    const said = await windows('alive', '-file', join(datos, 'tree.json'))
    check(!abierto() && said === 'alive=', `kiri open: ${abierto()}, ${said}`)
  } else if (what === 'survives' || what === 'ended' || what === 'sweep') {
    if (what !== 'sweep') await until(() => !abierto(), 50)
    await pausa(what === 'sweep' ? 0 : 1500)
    const text = rest.join(' ')
    const said = await windows(what === 'sweep' ? 'sweep' : 'left', '-file', join(datos, 'tree.json'), '-text', text)
    if (what === 'sweep') console.log('Swept:', said)
    else check(!abierto() && (said !== 'left=') === (what === 'survives'), said)
  } else if (what === 'background') {
    const said = await windows('background', '-file', join(datos, 'tree.json'), '-text', rest.join(' '))
    console.log('In the background:', said)
  } else if (what === 'none') {
    const said = await manda(`find label:"${rest.join(' ')}"`)
    check(said.includes('"count":0'), said.slice(0, 120))
  } else if (what === 'left-by-person') {
    const record = join(datos, 'at-work.json')
    const written = existsSync(record) ? JSON.parse(readFileSync(record, 'utf8')) : {}
    check(written.closed_by_person === true, `closed by the person: ${written.closed_by_person}`)
  } else if (what === 'cpu') {
    console.log('Processor:', rest.join(' '), '→', await windows('cpu', '-w', rest[0]))
  } else if (what === 'menu') {
    const said = await windows('menu', '-w', '3500')
    check(said === 'menu=Open kiri/-/Quit', said)
  } else if (what === 'explorer') {
    const said = await windows('explorer')
    check(said.replaceAll('\r', '') === 'taken=True\nthen icon=False\nand back icon=True', said)
  } else if (what === 'icon') {
    await pausa(600)
    const said = await windows('icon')
    check(said === `icon=${rest[0] === 'yes' ? 'True' : 'False'}`, said)
  } else if (what === 'shutdown') {
    await windows('shutdown')
    await until(() => !abierto(), 50)
    const record = join(datos, 'at-work.json')
    const written = existsSync(record) ? JSON.parse(readFileSync(record, 'utf8')) : {}
    const cut = Object.entries(written.chats ?? {}).filter(([, chat]) => chat.turn).map(([chat]) => chat)
    check(!abierto() && !written.closed_by_person && cut.length > 0,
      `kiri open: ${abierto()}, closed by the person: ${!!written.closed_by_person}, turns cut: ${cut.join(' ')}`)
  } else {
    check(false, 'there is no such check')
  }
}
