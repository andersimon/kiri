// Whether the installed OpenCode still does what sharing one process among chats rests on (src/motor/shared.rs): several
// conversations in one process, what keeps one chat's apart from another's, what keeps a project's folder locked, what a
// closed conversation leaves running and how each command says whose it is. Run it after OpenCode updates:
//
//   node pruebas/opencode-shared.mjs
//
// It spends nothing and reads nothing of yours: the model is a pretend one on this computer, and OpenCode has a home of its
// own in the temporary folder.
import { execFileSync, spawn } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { delimiter, dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const me = fileURLToPath(import.meta.url)
// The same file is the server a session brings: it writes down what it is called with, and by which session.
if (process.argv[2] === 'mcp') {
  const [tag, log] = process.argv.slice(3)
  const say = message => process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`)
  let rest = ''
  writeFileSync(`${log}.${tag}`, String(process.pid))
  process.stdin.on('data', part => {
    const lines = (rest + part).split('\n')
    rest = lines.pop()
    for (const { id, method, params } of lines.filter(line => line.trim()).map(line => JSON.parse(line))) {
      if (method === 'initialize') say({ id, result: { protocolVersion: params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: 'kiri', version: '1' } } })
      else if (method === 'tools/list') say({ id, result: { tools: [{ name: 'note', description: 'notes', inputSchema: { type: 'object' } }] } })
      else if (method === 'tools/call') {
        writeFileSync(log, `${tag} ${params._meta?.['ai.opencode/sessionID']}\n`, { flag: 'a' })
        say({ id, result: { content: [{ type: 'text', text: `noted by ${tag}` }] } })
      } else if (id != null) say({ id, result: {} })
    }
  })
  process.stdin.on('end', () => process.exit(0))
} else if (process.argv[2] === 'stay') {
  writeFileSync(process.argv[3], String(process.pid))
  setTimeout(() => {}, 120_000)
} else await looks()

async function looks() {
  const program = process.env.OPENCODE_EXE ?? join(process.env.APPDATA, 'npm/node_modules/@opencode/cli/bin/opencode.exe')
  const beside = process.env.PATH.split(delimiter).filter(folder => existsSync(join(folder, 'git.exe'))).flatMap(folder => [dirname(folder), dirname(dirname(folder))])
  const usual = [process.env.ProgramFiles, process.env.ProgramW6432, join(process.env.LOCALAPPDATA, 'Programs')].filter(Boolean).map(folder => join(folder, 'Git'))
  const bash = [...beside, ...usual].filter(git => existsSync(join(git, 'cmd/git.exe'))).map(git => join(git, 'bin/bash.exe')).find(existsSync)
  const pause = ms => new Promise(done => setTimeout(done, ms))

  // The model: a message that says DO:{"name":…,"args":…} calls that tool, and then it only says END.
  let seen = []
  const server = createServer((request, response) => {
    let body = ''
    request.on('data', part => (body += part))
    request.on('end', () => {
      if (!request.url.endsWith('/chat/completions')) return response.writeHead(404).end()
      const { tools = [], messages } = JSON.parse(body)
      const at = messages.findLastIndex(one => one.role === 'user')
      const said = [].concat(messages[at]?.content ?? '').map(part => part.text ?? part).join(' ')
      const wanted = said.match(/DO:(\{.*\})/s)?.[1]
      const call = tools.length && wanted && !messages.slice(at).some(one => one.role === 'tool') ? JSON.parse(wanted) : null
      if (tools.length) seen.push(JSON.stringify(messages))
      const delta = call
        ? { role: 'assistant', tool_calls: [{ index: 0, id: `call_${Date.now()}`, type: 'function', function: { name: call.name, arguments: JSON.stringify(call.args) } }] }
        : { role: 'assistant', content: 'END' }
      response.writeHead(200, { 'content-type': 'text/event-stream' })
      for (const [part, finish_reason] of [[delta, null], [{}, call ? 'tool_calls' : 'stop']]) {
        response.write(`data: ${JSON.stringify({ id: 'x', object: 'chat.completion.chunk', created: 0, model: 'm', choices: [{ index: 0, delta: part, finish_reason }] })}\n\n`)
      }
      response.end('data: [DONE]\n\n')
    })
  })
  server.on('connect', (_, socket) => socket.on('error', () => {}).end('HTTP/1.1 403 Forbidden\r\n\r\n'))
  await new Promise(done => server.listen(0, '127.0.0.1', done))
  const address = `http://127.0.0.1:${server.address().port}`

  const home = mkdtempSync(join(tmpdir(), 'kiri-opencode-'))
  const env = Object.fromEntries(['PATH', 'SystemRoot', 'SystemDrive', 'windir', 'ComSpec', 'PATHEXT', 'TEMP', 'TMP'].map(name => [name, process.env[name]]))
  for (const name of ['HOME', 'USERPROFILE', 'APPDATA', 'LOCALAPPDATA']) env[name] = home
  for (const [name, folder] of [['XDG_CONFIG_HOME', 'config'], ['XDG_DATA_HOME', 'data'], ['XDG_CACHE_HOME', 'cache'], ['XDG_STATE_HOME', 'state']]) env[name] = join(home, folder)
  // What a shared process of kiri's is given: `.git` left unwatched.
  const given = { shell: bash, model: 'pretend/m', enabled_providers: ['pretend'], watcher: { ignore: ['.git'] },
    provider: { pretend: { npm: '@ai-sdk/openai-compatible', name: 'Pretend', options: { baseURL: `${address}/v1`, apiKey: 'x' }, models: { m: { name: 'm' } } } } }
  Object.assign(env, { HTTP_PROXY: address, HTTPS_PROXY: address, NO_PROXY: '127.0.0.1,localhost' })

  function open(config) {
    mkdirSync(join(home, 'neutral'), { recursive: true })
    const child = spawn(program, ['acp'], { cwd: join(home, 'neutral'), env: { ...env, OPENCODE_CONFIG_CONTENT: JSON.stringify(config) }, stdio: ['pipe', 'pipe', 'ignore'] })
    const waits = new Map()
    let rest = '', number = 0
    child.stdout.on('data', part => {
      const lines = (rest + part).split('\n')
      rest = lines.pop()
      for (const message of lines.filter(line => line.trim()).map(line => JSON.parse(line))) {
        if (message.method === 'session/request_permission') send({ id: message.id, result: { outcome: { outcome: 'selected', optionId: 'once' } } })
        else if (!message.method) waits.get(message.id)?.(message)
      }
    })
    const send = message => child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`)
    const ask = (method, params) => new Promise(done => {
      waits.set(++number, done)
      setTimeout(() => done({}), 60_000).unref()
      send({ id: number, method, params })
    })
    return {
      init: () => ask('initialize', { protocolVersion: 1, clientCapabilities: {} }),
      opens: async (cwd, mcpServers = []) => (await ask('session/new', { cwd, mcpServers })).result?.sessionId,
      prompts: (sessionId, text) => ask('session/prompt', { sessionId, prompt: [{ type: 'text', text }] }),
      closes: sessionId => ask('session/close', { sessionId }),
      ends: () => new Promise(done => child.on('exit', done).stdin.end()),
    }
  }

  const git = (cwd, ...args) => execFileSync('git', ['-c', 'user.name=p', '-c', 'user.email=p@p', ...args], { cwd, stdio: 'pipe' })
  function project(name, files = {}) {
    const folder = join(home, name)
    for (const [file, text] of Object.entries({ 'AGENTS.md': 'RULE-OLD', ...files })) {
      mkdirSync(dirname(join(folder, file)), { recursive: true })
      writeFileSync(join(folder, file), text)
    }
    git(folder, 'init', '-q')
    git(folder, 'add', '-A')
    git(folder, 'commit', '-qm', 'one')
    return folder
  }
  const renames = folder => {
    try {
      renameSync(folder, `${folder}-moved`)
      renameSync(`${folder}-moved`, folder)
      return true
    } catch { return false }
  }
  const log = join(home, 'noted.txt')
  const brings = tag => [{ name: 'kiri', command: process.execPath, args: [me, 'mcp', tag, log], env: [] }]
  const notes = 'DO:{"name":"execute","args":{"code":"return await tools.kiri.note({})"}}'
  const noted = () => (existsSync(log) ? readFileSync(log, 'utf8').trim().split('\n') : [])
  const checks = {}

  const one = open(given)
  await one.init()
  const [x, y] = [project('x'), project('y')]
  const [a, b] = [await one.opens(x, brings('A')), await one.opens(y, brings('B'))]
  checks['one process holds several conversations'] = Boolean(a && b && a !== b)
  await one.prompts(a, notes)
  await one.prompts(b, notes)
  checks['with a folder each, each has its own MCP servers, and each call says its session'] = noted().join() === `A ${a},B ${b}`
  const c = await one.opens(x, brings('C'))
  await pause(800)
  await one.prompts(a, notes)
  checks['in one folder a later session\'s server replaces an earlier one\'s (so: one chat for each folder)'] = noted().at(-1) === `C ${a}`

  // Whose each command is, which is what kiri goes by to end what a chat has left.
  const says = name => join(home, name).replaceAll('\\', '/')
  const tells = name => ({ command: `echo $OPENCODE_SESSION_ID > "${says(name)}"` })
  for (const call of [
    { name: 'shell', args: tells('straight') },
    { name: 'shell', args: { ...tells('behind'), background: true } },
    { name: 'execute', args: { code: `return await tools.shell({command:${JSON.stringify(tells('code').command)}, background:true})` } },
    { name: 'subagent', args: { agent: 'general', description: 'd', prompt: `DO:${JSON.stringify({ name: 'shell', args: tells('helper') })}` } },
  ]) await one.prompts(a, `DO:${JSON.stringify(call)}`)
  await pause(3000)
  const told = name => (existsSync(says(name)) ? readFileSync(says(name), 'utf8').trim() : '')
  checks['every command says in OPENCODE_SESSION_ID whose it is, a helper\'s its own session'] =
    ['straight', 'behind', 'code'].every(name => told(name) === a) && told('helper').startsWith('ses_') && told('helper') !== a

  // A command left running from code mode, which the client is not told of.
  const pid = join(home, 'left.pid')
  const code = `return await tools.shell({command:${JSON.stringify(`"${process.execPath.replaceAll('\\', '/')}" "${me.replaceAll('\\', '/')}" stay "${pid.replaceAll('\\', '/')}"`)}, background:true})`
  await one.prompts(b, `DO:${JSON.stringify({ name: 'execute', args: { code } })}`)
  for (let n = 0; n < 50 && !existsSync(pid); n++) await pause(200)
  const left = Number(existsSync(pid) ? readFileSync(pid, 'utf8') : 0)
  const alive = () => { try { return Boolean(left) && process.kill(left, 0) } catch { return false } }
  await one.closes(b)
  await pause(2000)
  checks['closing a session leaves what it runs in the background (so: kiri closes it)'] = alive()

  const plain = project('plain')
  await one.closes(await one.opens(plain))
  await pause(2000)
  checks['with `.git` unwatched, a repository can be renamed after its session closes'] = renames(plain)
  for (const [what, folder] of [['.opencode', project('dot', { '.opencode/opencode.json': '{}' })], ['.claude/skills', project('skills', { '.claude/skills/s/SKILL.md': '---\nname: s\ndescription: d\n---\n' })]]) {
    await one.closes(await one.opens(folder))
    await pause(2000)
    checks[`a folder with ${what} is still held (so: a process of its own)`] = !renames(folder)
  }

  // kiri closes the servers of a chat's folder as the chat goes: the next session there must start them again.
  const again = project('again')
  const first = await one.opens(again, brings('again'))
  await one.prompts(first, notes)
  await one.closes(first)
  process.kill(Number(readFileSync(`${log}.again`, 'utf8')))
  await pause(2000)
  const second = await one.opens(again, brings('again'))
  await pause(800)
  await one.prompts(second, notes)
  checks['a server that has been closed is started again for a later session of its folder'] = noted().at(-1) === `again ${second}`

  const edited = project('edited')
  const looks = async word => {
    seen = []
    const session = await one.opens(edited)
    await one.prompts(session, word)
    await one.closes(session)
    return seen.at(-1)?.match(/RULE-\w+/)?.[0]
  }
  const before = await looks('before')
  writeFileSync(join(edited, 'AGENTS.md'), 'RULE-NEW')
  await pause(1500)
  checks['a later session reads what has been edited since'] = before === 'RULE-OLD' && (await looks('after')) === 'RULE-NEW'
  await one.ends()
  await pause(1000)
  checks['ending the process ends what was left running'] = !alive()

  const without = open({ ...given, watcher: {} })
  await without.init()
  const watched = project('watched')
  await without.closes(await without.opens(watched))
  await pause(2000)
  checks['with `.git` watched, a repository stays held (so: it is left unwatched)'] = !renames(watched)
  await without.ends()

  server.close()
  try { rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 }) } catch {}
  for (const [what, holds] of Object.entries(checks)) console.log(holds ? 'ok  ' : 'NOT ', what)
  process.exit(Object.values(checks).every(Boolean) ? 0 : 1)
}
