// What `guiones/rest.txt` looks at: whether the program of a chat's fake AI is running under the driven kiri, and whether
// it took its conversation up again. It only reads the list of processes.
//
//   sigue rest.mjs gone|there|resumed [opencode]
import { execFile } from 'node:child_process'
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'

const processes = () => new Promise((done, failed) => execFile('powershell.exe', ['-NoProfile', '-Command',
  'Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, CommandLine | ConvertTo-Json -Compress'],
{ maxBuffer: 64 * 1024 * 1024 }, (error, out) => error ? failed(error) : done(JSON.parse(out))))

/** Those that came out of that one. */
function below(all, pid) {
  const found = [pid]
  for (const parent of found) found.push(...all.filter(one => one.ParentProcessId === parent && !found.includes(one.ProcessId)).map(one => one.ProcessId))
  return all.filter(one => found.includes(one.ProcessId))
}

/** The fake Claude of a chat, not the ones kiri opens to ask for a list or a title. */
const IS = {
  claude: command => command.includes('claude.mjs') && command.includes('--replay-user-messages'),
  opencode: command => command.includes('ia.mjs'),
}

/** The one conversation the fake Claude has written down, and what the person said in it. */
function written(datos) {
  const projects = join(datos, 'home', '.claude', 'projects')
  const files = readdirSync(projects, { recursive: true }).filter(name => name.endsWith('.jsonl'))
  const said = files.flatMap(name => readFileSync(join(projects, name), 'utf8').split('\n').filter(Boolean).map(line => JSON.parse(line)))
    .filter(row => row.type === 'user' && Array.isArray(row.message.content) && row.message.content[0].type === 'text')
    .map(row => row.message.content[0].text.replace(/^(?:<system-reminder>[^]*?<\/system-reminder>\s*)+/, '').trim())
  return { sessions: files.map(name => name.split(/[\\/]/).at(-1).replace('.jsonl', '')), said }
}

export default async function ({ args: [expected, which = 'claude'], datos, kiri }) {
  const mine = below(await processes(), kiri())
  const engines = mine.filter(one => one.Name === 'node.exe' && IS[which](one.CommandLine ?? ''))
  const check = (right, what) => {
    console.log(right ? 'Right:' : 'WRONG:', which, what)
    if (!right) process.exitCode = 1
  }
  if (expected === 'gone') return check(engines.length === 0, `no program of its AI is running (${engines.length})`)
  check(engines.length === 1, `the program of its AI is running (${engines.length})`)
  if (expected === 'resumed') {
    const { sessions, said } = written(datos)
    check(sessions.length === 1, `one conversation is written down (${sessions.length})`)
    check(engines[0]?.CommandLine.includes(`--resume ${sessions[0]}`), 'it was opened taking that one up')
    check(said.filter(text => text === 'again').length === 1, `"again" arrived once: ${JSON.stringify(said)}`)
  }
}
