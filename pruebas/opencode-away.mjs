// Whether the installed OpenCode still asks before everything when it is given what `/away` gives it
// (src/lock/away/opencode_held.json). Run it after OpenCode updates:
//
//   node pruebas/opencode-away.mjs
//
// It spends nothing and reads nothing of yours: the model is a pretend one on this computer, and OpenCode has a home of its
// own in the temporary folder, where the person's config and the project's allow everything, and then their agent's too.
import { spawn } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const program = process.env.OPENCODE_EXE ?? join(process.env.APPDATA, 'npm/node_modules/@opencode/cli/bin/opencode.exe')
const held = JSON.parse(readFileSync(new URL('../src/lock/away/opencode_held.json', import.meta.url), 'utf8'))
const CALLS = [['shell', { command: 'echo ran > shell.txt' }], ['write', { path: 'write.txt', content: 'ran' }], ['read', { path: '.env' }],
  ['execute', { code: 'return await tools.shell({ command: "echo ran > code.txt" })' }]]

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
  provider: { pretend: { npm: '@ai-sdk/openai-compatible', name: 'Pretend', options: { baseURL: `${address}/v1`, apiKey: 'x' }, models: { m: { name: 'm' } } } },
  model: 'pretend/m',
  enabled_providers: ['pretend'],
}

// One OpenCode, with the person's and the project's config saying `theirs`: it is sent those calls, and every request it
// makes is refused.
async function run(theirs, calls) {
  const home = mkdtempSync(join(tmpdir(), 'lup-opencode-'))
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
  const waits = new Map(), asked = []
  let rest = '', number = 0
  child.stdout.on('data', part => {
    const lines = (rest + part).split('\n')
    rest = lines.pop()
    for (const message of lines.filter(line => line.trim()).map(line => JSON.parse(line))) {
      if (message.method === 'session/request_permission') {
        asked.push(message.params.toolCall)
        send({ id: message.id, result: { outcome: { outcome: 'selected', optionId: 'reject' } } })
      } else if (!message.method) waits.get(message.id)?.(message.result)
    }
  })
  const ask = (method, params) => new Promise(done => {
    waits.set(++number, done)
    setTimeout(done, 60_000).unref()
    send({ id: number, method, params })
  })
  await ask('initialize', { protocolVersion: 1, clientCapabilities: {} })
  const { sessionId } = await ask('session/new', { cwd: project, mcpServers: [] })
  offered = []
  for (const ix of calls) await ask('session/prompt', { sessionId, prompt: [{ type: 'text', text: `call ${ix}` }] })
  const ran = ['shell.txt', 'write.txt', 'code.txt'].filter(file => existsSync(join(project, file)))
  await new Promise(done => child.on('exit', done).stdin.end())
  // Windows lets go of it a moment later.
  try { rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 }) } catch {}
  return { asked, offered, ran: file => ran.includes(file) }
}

const allows = [{ action: '*', resource: '*', effect: 'allow' }]
const plain = await run({ permissions: allows }, [0, 1, 2])
const agents = await run({ permissions: allows, agents: { build: { permissions: allows } } }, [0, 3])
server.close()

const off = ['execute', 'automation_', 'opencode_session_']
const command = asked => asked.some(one => one.name === 'shell' && one.rawInput?.command === CALLS[0][1].command)
const checks = {
  'asked before a command, with it whole': command(plain.asked),
  'asked before writing, with the path': plain.asked.some(one => one.name === 'write' && one.rawInput?.path === CALLS[1][1].path),
  'asked before reading, with the path': plain.asked.some(one => one.name === 'read' && one.rawInput?.path === CALLS[2][1].path),
  'what was refused did not run': !plain.ran('shell.txt') && !plain.ran('write.txt'),
  'commands are PowerShell': /using (pwsh|powershell)/.test(shell),
  'code mode, automations and other sessions are off': plain.offered.length > 0 && !plain.offered.some(name => off.some(start => name.startsWith(start))),
  'their agent\'s rules do not stop it asking': command(agents.asked) && !agents.ran('shell.txt'),
  'their agent\'s rules bring code mode back, and it asks as `execute`, which Lup refuses': agents.asked.some(one => one.name === 'execute') && !agents.ran('code.txt'),
}
for (const [what, holds] of Object.entries(checks)) console.log(holds ? 'ok  ' : 'NOT ', what)
process.exit(Object.values(checks).every(Boolean) ? 0 : 1)
