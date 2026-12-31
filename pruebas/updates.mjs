// The update from end to end, in a throwaway folder, with a fake GitHub and a fake AI: a driven kiri finds a new version,
// downloads it, checks it, replaces itself and keeps its chats.
//
//   node pruebas/updates.mjs <the new kiri.exe> <throwaway folder> [restart | broken | dies | quit | itself]
//
// The one that starts is target/debug/kiri.exe. Both are `manejo` builds; the new one says a higher version (Cargo.toml and
// recursos/kiri.rc changed only to build it). "restart": "Restart now". "broken": the new one does not open, and is not put in
// place. "dies": it proves that it opens and then does not, and the old one comes back. "quit": "When I close kiri". "itself": "Update by itself", from the notification area. Photos go to pruebas/fotos/updates-<what>/. It touches only that folder, and
// ends only what runs from it.
import { execFileSync, spawn } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, openSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { connect } from 'node:net'
import { delimiter, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { github } from './github.mjs'
import { prepara } from './memoria.mjs'

const [newer, work, what = 'restart'] = process.argv.slice(2)
if (!newer || !work) throw new Error('node pruebas/updates.mjs <new kiri.exe> <throwaway folder> [restart|broken|dies|quit|itself]')
const here = fileURLToPath(new URL('.', import.meta.url))
const [datos, app, project] = ['datos', 'app', 'project'].map(name => resolve(work, name))
const photos = join(here, 'fotos', `updates-${what}`)
for (const folder of [datos, app, project, photos]) {
  rmSync(folder, { recursive: true, force: true })
  mkdirSync(folder, { recursive: true })
}
const [program, previous, failed] = ['kiri.exe', 'kiri-previous.exe', 'kiri-failed.exe'].map(name => join(app, name))
copyFileSync(process.env.KIRI_EXE ?? join(here, '..', 'target', 'debug', 'kiri.exe'), program)
const [old_bytes, new_bytes] = [program, newer].map(file => readFileSync(file))

prepara(datos, project, { mesa: [[1], [2]], piezas: 4, english: true, tema: 'Atlantic' })
const memory = () => JSON.parse(readFileSync(join(datos, 'memoria.json'), 'utf8'))
const before = memory()
// By itself, a message is sent while it downloads: the box starts empty.
if (what === 'itself') before.updates = { mode: 'Itself' }
else before.hilos[0].borrador = 'half written, not sent yet'
writeFileSync(join(datos, 'memoria.json'), JSON.stringify(before))

const pipe = `kiri-updates-${process.pid}`
const environment = {
  ...process.env,
  KIRI_DATOS: datos,
  KIRI_VENTANA: '-3600,100,1600,1000',
  GPUI_KIT_DRIVER: `socket:${pipe}`,
  KIRI_NODE: process.execPath,
  KIRI_ENGLISH: '1',
  ...await github(datos, { version: '0.6.0', exe: newer, notes: '- A test release', slow: what === 'itself' ? 250 : 0 }),
  // Seconds, and not the half hour, without anybody at it.
  ...(what === 'itself' ? { KIRI_UPDATE_IDLE: '3' } : {}),
}
const path = Object.keys(environment).find(name => name.toUpperCase() === 'PATH') ?? 'PATH'
environment[path] = [join(here, 'ia-de-mentira'), environment[path]].join(delimiter)
if (what === 'broken') environment.KIRI_UPDATE_BROKEN = '1'
if (what === 'dies') environment.KIRI_UPDATE_BROKEN = 'in-place'

const sleep = ms => new Promise(done => setTimeout(done, ms))
const check = (good, said) => {
  console.log(good ? 'Good:' : 'MAL:', said)
  if (!good) process.exitCode = 1
}
async function until(is, said, seconds = 60) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(300)) {
    if (await is()) return
  }
  throw new Error(`Waited ${seconds} s for ${said}`)
}

/** What runs from the throwaway folder, and nothing else. */
function running() {
  const script = 'Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($env:KIRI_APP) }'
    + ' | ForEach-Object { "$($_.ProcessId)|$($_.CommandLine)" }'
  const said = execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script],
    { env: { ...process.env, KIRI_APP: `${app}\\` }, encoding: 'utf8' })
  return said.split(/\r?\n/).filter(Boolean).map(line => {
    const [pid, ...command] = line.split('|')
    return { pid: Number(pid), command: command.join('|') }
  })
}

/** The driver of whichever kiri is open: each serves the pipe in its turn. */
let socket
async function driver() {
  socket?.destroy()
  await until(() => new Promise(done => {
    const one = connect(`\\\\.\\pipe\\${pipe}`)
    one.once('connect', () => {
      socket = one
      one.setEncoding('utf8').on('error', () => {})
      done(true)
    })
    one.once('error', () => done(false))
  }), 'the window to answer')
}
function send(command) {
  return new Promise(done => {
    let said = ''
    const hears = text => {
      said += text
      if (said.includes('\n')) {
        socket.off('data', hears)
        done(said.trim())
      }
    }
    socket.on('data', hears)
    socket.write(`${command}\n`)
    setTimeout(() => done('no answer'), 15000).unref()
  })
}
const sees = async label => /"count":[1-9]/.test(await send(`find label:${JSON.stringify(label)}`))
const photo = name => send(`screenshot ${join(photos, name).replaceAll('\\', '/')}`)
const click = async label => {
  await until(() => sees(label), `the button "${label}"`)
  await sleep(500)
  check((await send(`click label:${JSON.stringify(label)}`)).includes('"ok":true'), `clicked "${label}"`)
}

const log = openSync(join(work, 'kiri.log'), 'w')
const first = spawn(program, [], { cwd: work, env: environment, stdio: ['ignore', log, log] })
let first_gone = false
first.on('exit', () => { first_gone = true })

const windows = pid => execFileSync('powershell.exe',
  ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(here, 'tray.ps1'), '-id', String(pid), '-do', 'windows'],
  { encoding: 'utf8' }).trim()
const close = pid => execFileSync('powershell.exe', ['-NoProfile', '-Command', `(Get-Process -Id ${pid}).CloseMainWindow() | Out-Null`])

/** "Update by itself": downloaded without asking while an AI works, and put in place from the notification area. */
async function by_itself() {
  await driver()
  await until(() => sees('New thread (Ctrl N)'), 'the window')
  await send('type piensa 25')
  await send('key enter')
  await sleep(1500)
  check(!await sees('Update'), 'no card: it is not asked')
  close(first.pid)
  await sleep(1500)
  check(windows(first.pid).startsWith('main=False tray=True'), `closed with an AI at work, it goes to the tray: ${windows(first.pid)}`)
  await until(() => existsSync(join(datos, 'updates', 'kiri-0.6.0.zip')), 'the download', 60)
  check(!first_gone, 'it does not restart while the AI works')
  socket.destroy()
  await until(() => first_gone, 'it to restart by itself once the AI is done', 90)
  let one
  await until(() => {
    const all = running()
    one = all.find(one => one.command.includes('--updated tray'))
    return one && !all.some(one => one.command.includes('--finishes-update'))
  }, 'the new one, in the tray')
  await sleep(1500)
  check(windows(one.pid).startsWith('main=False tray=True'), `it comes back in the tray: ${windows(one.pid)}`)
  check(readFileSync(program).equals(new_bytes), 'kiri.exe is the new one')
  // The person opens kiri again: the one in the tray shows itself.
  spawn(program, [], { cwd: work, env: environment, stdio: ['ignore', log, log] })
  await driver()
  await sleep(1500)
  check(windows(one.pid).startsWith('main=True tray=False'), `a second start shows it: ${windows(one.pid)}`)
}

try {
  if (what !== 'itself') await driver()
  else await by_itself()
  if (what !== 'itself') await click('Update')
  if (what !== 'itself') {
    await until(() => sees('Restart now'), 'the download', 120)
    await photo('1-downloaded.png')
  }
  if (what === 'itself') {
    // Done above.
  } else if (what === 'quit') {
    await click('When I close kiri')
    await sleep(1500)
    await photo('2-at-close.png')
    socket.destroy()
    execFileSync('powershell.exe', ['-NoProfile', '-Command', `(Get-Process -Id ${first.pid}).CloseMainWindow() | Out-Null`])
    await until(() => first_gone, 'the window to close')
    await until(() => running().length === 0, 'the change and the proof to end')
    check(readFileSync(program).equals(new_bytes), 'kiri.exe is the new one')
    check(readFileSync(previous).equals(old_bytes), 'kiri-previous.exe is the old one')
    check(!existsSync(failed) && !existsSync(join(datos, 'updates', 'note')), 'it proved that it opens: nothing went back')
    check(!readdirSync(join(datos, 'updates')).some(name => name.endsWith('.zip')), 'the download is gone')
    // The person opens it again.
    spawn(program, [], { cwd: work, env: environment, stdio: ['ignore', log, log] })
    await driver()
  } else if (what === 'broken') {
    await click('Restart now')
    await until(() => memory().updates.failed === '0.6.0', 'it to say that the new one did not open')
    check(!first_gone, 'the one that was open stays')
  } else {
    await click('Restart now')
    // The window answers while the new one proves that it opens. The driver does not find the card's words: they are in
    // the photo.
    await sleep(300)
    check((await send('find label:"Restart now"')).includes('"count":0'), 'the window answers, and the button has gone')
    await photo('2-getting-ready.png')
    socket.destroy()
    await until(() => first_gone, 'the first one to leave')
    const wanted = what === 'dies' ? '--reopens' : '--updated'
    await until(() => {
      const all = running()
      return all.some(one => one.command.includes(wanted)) && !all.some(one => one.command.includes('--finishes-update'))
    }, `the watcher to be done and one opened with ${wanted}`)
    await driver()
  }
  await until(() => sees('New thread (Ctrl N)'), 'the window')
  await sleep(2500)
  await photo('3-after.png')
  const now = memory()
  if (what === 'broken' || what === 'dies') {
    check(readFileSync(program).equals(old_bytes), 'kiri.exe is the old one')
    // It is kiri-failed.exe for a moment: the one from before removes it as it opens.
    const next = join(app, 'kiri-next.exe')
    check(!existsSync(failed) && !existsSync(previous) && !existsSync(next), 'nothing is left beside it')
    // The sentence is in 3-after.png: the driver does not find the words of a notification.
    check(!existsSync(join(datos, 'updates', 'note')), 'no note is left to be told')
    check(!readdirSync(join(datos, 'updates')).some(name => name.endsWith('.zip')), 'the download is gone')
    check(now.updates.failed === '0.6.0', 'that version is not offered again by itself')
    check(!await sees('Update') && !await sees('kiri 0.6.0 is available'), 'neither card nor line for it')
  } else if (what === 'restart' || what === 'itself') {
    check(readFileSync(program).equals(new_bytes), 'kiri.exe is the new one')
    check(readFileSync(previous).equals(old_bytes), 'kiri-previous.exe is the old one')
    check(now.updates.found === null, 'it no longer offers itself')
  }
  // By itself, a message has gone in the meantime, which may have moved its session on.
  const chats = saved => JSON.stringify(saved.hilos.map(({ id, titulo, sesion, borrador }) =>
    what === 'itself' ? [id, titulo] : [id, titulo, sesion, borrador ?? '']))
  check(chats(now) === chats(before), `the chats, their sessions and the draft are kept: ${chats(now)}`)
  check(JSON.stringify(now.mesa) === JSON.stringify(before.mesa), 'the table is as it was')
  await send('quit')
  await until(() => running().length === 0, 'it to close')
} catch (error) {
  console.log('MAL:', error.message)
  process.exitCode = 1
  await photo('failed.png').catch(() => {})
} finally {
  socket?.destroy()
  for (const { pid, command } of running()) {
    console.log('Ending what was left:', pid, command)
    process.kill(pid)
  }
  console.log('Photos in', photos)
}
