// What `guiones/shared.txt` looks at: how many programs of the fake OpenCode are running under the driven kiri, and that
// each chat was told its own answers and none of the other's. It only reads the list of processes and what kiri saved.
//
//   sigue shared.mjs apart     makes the second chat's folder a repository of its own, with its own memory: it is in the
//                              script's throwaway data, inside this repository, whose memory it would be given
//   sigue shared.mjs 1 [1=one 2=two]
import { execFile, execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'

const processes = () => new Promise((done, failed) => execFile('powershell.exe', ['-NoProfile', '-Command',
  'Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, CommandLine | ConvertTo-Json -Compress'],
{ maxBuffer: 64 * 1024 * 1024 }, (error, out) => error ? failed(error) : done(JSON.parse(out))))

export default async function ({ args: [count, ...told], datos, kiri }) {
  if (count === 'apart') return execFileSync('git', ['init', '-q', join(datos, 'otra-carpeta')])
  const all = await processes()
  const mine = [kiri()]
  for (const parent of mine) mine.push(...all.filter(one => one.ParentProcessId === parent && !mine.includes(one.ProcessId)).map(one => one.ProcessId))
  const running = all.filter(one => mine.includes(one.ProcessId) && one.Name === 'node.exe' && one.CommandLine?.includes('ia.mjs'))
  const check = (right, what) => {
    console.log(right ? 'Right:' : 'WRONG:', what)
    if (!right) process.exitCode = 1
  }
  check(running.length === Number(count), `${count} program(s) of the fake OpenCode are running (${running.length})`)
  // The last thing each chat was answered.
  const answered = chat => JSON.parse(readFileSync(join(datos, 'hilos', `${chat}.json`), 'utf8')).findLast(piece => piece.Respuesta)?.Respuesta.texto.trim()
  const words = told.map(one => one.split('='))
  for (const [chat, word] of words) {
    const said = answered(chat)
    const others = words.filter(([other]) => other !== chat).map(([, theirs]) => theirs)
    check(said?.endsWith(word) && !others.some(theirs => said.includes(theirs)), `chat ${chat} was answered "${word}" and nothing of another's: ${JSON.stringify(said)}`)
  }
}
