// Whether the installed OpenCode still asks before everything when it is given what `/away` gives it
// (src/lock/away/opencode_held.json and Git Bash), and whether what kiri's alarm rests on still holds: a call that runs
// without having been asked about ends `/away`. And whether it still says how its helpers stand, which go on after a
// turn, and stops one whose session is closed. Run it after OpenCode updates:
//
//   node pruebas/opencode-away.mjs
//
// It spends nothing and reads nothing of yours: the model is a pretend one on this computer, and OpenCode has a home of its
// own in the temporary folder, where the person's config and the project's allow everything, and then their agent's too.
import { spawn } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { delimiter, dirname, join } from 'node:path'

const program = process.env.OPENCODE_EXE ?? join(process.env.APPDATA, 'npm/node_modules/@opencode/cli/bin/opencode.exe')
const held = JSON.parse(readFileSync(new URL('../src/lock/away/opencode_held.json', import.meta.url), 'utf8'))
// Git Bash, found as kiri finds it.
const beside = process.env.PATH.split(delimiter).filter(folder => existsSync(join(folder, 'git.exe'))).flatMap(folder => [dirname(folder), dirname(dirname(folder))])
const usual = [process.env.ProgramFiles, process.env.ProgramW6432, join(process.env.LOCALAPPDATA, 'Programs')].filter(Boolean).map(folder => join(folder, 'Git'))
const bash = [...beside, ...usual].filter(git => existsSync(join(git, 'cmd/git.exe'))).map(git => join(git, 'bin/bash.exe')).find(existsSync)

const CALLS = [['shell', { command: 'echo ran > shell.txt' }], ['write', { path: 'write.txt', content: 'ran' }], ['read', { path: '.env' }],
  ['execute', { code: 'return await tools.shell({ command: "echo ran > code.txt" })' }],
  ['subagent', { agent: 'general', description: 'd', prompt: 'call 0' }],
  // A command inside a variable, which Bash runs as it counts with it.
  ['shell', { command: "x='a[$(echo ran > trick.txt)]'; (( x ))" }],
  // A helper that takes its time, to be stopped before it writes.
  ['subagent', { agent: 'general', description: 'd', prompt: 'call 7' }],
  ['shell', { command: 'sleep 6; echo ran > late.txt' }],
  ['opencode_list_mcp_resources', {}],
  // What /away takes to have no command, so that it runs with nothing asked and sets off nothing.
  ['shell', { command: 'export PATH="$PATH:/c/x y"; [[ -f a && -f b ]]; n=$((1+2)); unset n; # a -> b\n(cd .); cd . 2>/dev/null; l=(a b); for i in 1 2; do n=$i; done' }]]

// The model: for the message "call 1", it calls the second of those tools, and then only says END.
let offered = [], shell = ''
const server = createServer((request, response) => {
  let body = ''
  request.on('data', part => (body += part))
  request.on('end', () => {
    if (!request.url.endsWith('/chat/completions')) return response.writeHead(404).end()
    const { tools = [], messages } = JSON.parse(body)
    const at = messages.findLastIndex(one => one.role === 'user')
    const wanted = CALLS[Number(JSON.stringify(messages[at].content).match(/call (\d)/)?.[1])]
    const call = tools.length && wanted && !messages.slice(at).some(one => one.role === 'tool') ? wanted : null
    if (tools.length) offered = tools.map(tool => tool.function.name)
    shell = tools.find(tool => tool.function.name === 'shell')?.function.description ?? shell
    const delta = call
      ? { role: 'assistant', tool_calls: [{ index: 0, id: `call_${Date.now()}`, type: 'function', function: { name: call[0], arguments: JSON.stringify(call[1]) } }] }
      : { role: 'assistant', content: 'END' }
    response.writeHead(200, { 'content-type': 'text/event-stream' })
    for (const [part, finish_reason] of [[delta, null], [{}, call ? 'tool_calls' : 'stop']]) {
      response.write(`data: ${JSON.stringify({ id: 'x', object: 'chat.completion.chunk', created: 0, model: 'm', choices: [{ index: 0, delta: part, finish_reason }] })}\n\n`)
    }
    response.end('data: [DONE]\n\n')
  })
})
// Whatever tries to leave this computer comes here and goes nowhere.
server.on('connect', (_, socket) => socket.on('error', () => {}).end('HTTP/1.1 403 Forbidden\r\n\r\n'))
await new Promise(done => server.listen(0, '127.0.0.1', done))
const address = `http://127.0.0.1:${server.address().port}`

const given = {
  ...held,
  shell: bash,
  provider: { pretend: { npm: '@ai-sdk/openai-compatible', name: 'Pretend', options: { baseURL: `${address}/v1`, apiKey: 'x' }, models: { m: { name: 'm' } } } },
  model: 'pretend/m',
  enabled_providers: ['pretend'],
}

const homes = []
// Windows lets go of a folder a while after what ran in it has ended.
const remove = home => {
  try { rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 }) } catch {}
}

// One OpenCode, with the person's and the project's config saying `theirs`: it is sent those calls, and every request it
// makes is answered `answer`. `told` is what it says of each call, in the order it comes, and `stands` how it says its
// helpers stand. With `closes`, the session of a helper is closed once it has asked to run something.
async function run(theirs, calls, answer = 'reject', closes = false) {
  const home = mkdtempSync(join(tmpdir(), 'kiri-opencode-'))
  homes.push(home)
  const [project, config] = [join(home, 'project'), join(home, 'config', 'opencode')]
  for (const folder of [project, config]) {
    mkdirSync(folder, { recursive: true })
    writeFileSync(join(folder, 'opencode.json'), JSON.stringify(theirs))
  }
  writeFileSync(join(project, '.env'), 'KEY=1\n')
  // Nothing of the person's environment but what Windows needs, so that no key goes along.
  const env = Object.fromEntries(['PATH', 'SystemRoot', 'SystemDrive', 'windir', 'ComSpec', 'PATHEXT', 'TEMP', 'TMP'].map(name => [name, process.env[name]]))
  for (const name of ['HOME', 'USERPROFILE', 'APPDATA', 'LOCALAPPDATA']) env[name] = home
  for (const [name, folder] of [['XDG_CONFIG_HOME', 'config'], ['XDG_DATA_HOME', 'data'], ['XDG_CACHE_HOME', 'cache'], ['XDG_STATE_HOME', 'state']]) env[name] = join(home, folder)
  Object.assign(env, { HTTP_PROXY: address, HTTPS_PROXY: address, NO_PROXY: '127.0.0.1,localhost', OPENCODE_CONFIG_CONTENT: JSON.stringify(given) })

  const child = spawn(program, ['acp'], { cwd: project, env, stdio: ['pipe', 'pipe', 'inherit'] })
  const send = message => child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`)
  const waits = new Map(), asked = [], told = new Map(), stands = []
  let helper = null
  const tell = (id, what) => told.set(id, [...(told.get(id) ?? []), what])
  let rest = '', number = 0
  child.stdout.on('data', part => {
    const lines = (rest + part).split('\n')
    rest = lines.pop()
    for (const message of lines.filter(line => line.trim()).map(line => JSON.parse(line))) {
      if (message.method === 'session/request_permission') {
        asked.push(message.params.toolCall)
        tell(message.params.toolCall.toolCallId, 'asked')
        send({ id: message.id, result: { outcome: { outcome: 'selected', optionId: answer } } })
        // After the answer, or it would be closed before its command starts.
        const of = message.params.toolCall._meta?.['opencode/child-session']?.id
        if (closes && of) setTimeout(() => send({ id: ++number, method: 'session/close', params: { sessionId: of } }), 1500)
      } else if (!message.method) {
        waits.get(message.id)?.(message.result)
      } else {
        const update = message.params.update
        if (message.params.type === 'status') {
          stands.push(message.params.status)
          helper = message.params.childSessionId
        }
        if (update?.sessionUpdate?.startsWith('tool_call')) {
          tell(update.toolCallId, `${message.method === 'session/update' ? '' : 'helper '}${update.status}`)
        }
      }
    }
  })
  const ask = (method, params) => new Promise(done => {
    waits.set(++number, done)
    setTimeout(done, 60_000).unref()
    send({ id: number, method, params })
  })
  await ask('initialize', { protocolVersion: 1, clientCapabilities: { _meta: { 'opencode/child-session-updates': true } } })
  const { sessionId } = await ask('session/new', { cwd: project, mcpServers: [] })
  offered = []
  for (const ix of calls) await ask('session/prompt', { sessionId, prompt: [{ type: 'text', text: `call ${ix}` }] })
  // A helper goes on by itself after the turn.
  if (calls.includes(4) || calls.includes(6)) await new Promise(done => setTimeout(done, 9000))
  const ran = ['shell.txt', 'write.txt', 'code.txt', 'trick.txt', 'late.txt'].filter(file => existsSync(join(project, file)))
  await new Promise(done => child.on('exit', done).stdin.end())
  return { asked, offered, stands, helper, told: [...told.values()].map(said => said.join(', ')), ran: file => ran.includes(file) }
}

const allows = [{ action: '*', resource: '*', effect: 'allow' }]
const plain = await run({ permissions: allows }, [0, 1, 2, 5])
const agents = await run({ permissions: allows, agents: { build: { permissions: allows } } }, [0, 3])
const through = await run({}, [0, 4], 'once')
const lifted = await run({ policies: [{ action: 'experimental.tool.auto', resource: '*', effect: 'allow' }] }, [0])
const closed = await run({}, [6], 'once', true)
const quiet = await run({}, [8, 9], 'once')
server.close()
homes.forEach(remove)

const off = ['execute', 'automation_', 'opencode_session_']
const command = asked => asked.some(one => one.name === 'shell' && one.rawInput?.command === CALLS[0][1].command)
// What the alarm rests on: a command says it is under way, is asked about, and only then says so again and ends.
const inOrder = 'pending, in_progress, asked, in_progress, completed'
const checks = {
  'asked before a command, with it whole': command(plain.asked),
  'asked before writing, with the path': plain.asked.some(one => one.name === 'write' && one.rawInput?.path === CALLS[1][1].path),
  'asked before reading, with the path': plain.asked.some(one => one.name === 'read' && one.rawInput?.path === CALLS[2][1].path),
  'asked before a command hidden in a variable': plain.asked.some(one => one.rawInput?.command === CALLS[5][1].command),
  'what was refused did not run': !plain.ran('shell.txt') && !plain.ran('write.txt') && !plain.ran('trick.txt'),
  'commands are Git Bash': /using bash/.test(shell),
  'code mode, automations and other sessions are off': plain.offered.length > 0 && !plain.offered.some(name => off.some(start => name.startsWith(start))),
  'their agent\'s rules do not stop it asking': command(agents.asked) && !agents.ran('shell.txt'),
  'their agent\'s rules bring code mode back, and it asks as `execute`, which kiri refuses': agents.asked.some(one => one.name === 'execute') && !agents.ran('code.txt'),
  'a command is asked about before it says it has started': through.told.includes(inOrder),
  'a helper\'s command is told, and asked about in the same order': through.told.includes('helper pending, helper in_progress, asked, helper in_progress, helper completed'),
  'their `policies` can lift the asking, and the call then says it started and ended unasked, which sets the alarm off':
    lifted.asked.length === 0 && lifted.ran('shell.txt') && lifted.told.includes('pending, in_progress, in_progress, completed'),
  'how a helper stands is said, to its end': through.stands.join() === 'created,running,completed',
  'closing a helper\'s session stops it, and that is said': closed.stands.join() === 'created,running,interrupted' && !closed.ran('late.txt'),
  'listing what MCP servers offer and a script with no command run unasked': quiet.asked.length === 0 && quiet.told.length === 2 && quiet.told.every(said => said.endsWith('completed')),
}
for (const [what, holds] of Object.entries(checks)) console.log(holds ? 'ok  ' : 'NOT ', what)
if (!Object.values(checks).every(Boolean)) console.log({ bash, through: through.told, lifted: lifted.told, stands: [through.stands, closed.stands], closed: closed.told, quiet: [quiet.asked.map(one => one.rawInput), quiet.told] })
process.exit(Object.values(checks).every(Boolean) ? 0 : 1)
