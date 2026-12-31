// Una IA de mentira que habla la lengua común («Agent Client Protocol»), para ver kiri trabajando, esperando
// o fallando sin gastar. Hace lo que diga la primera palabra del mensaje, y el número son los segundos:
//   trabaja 8    piensa, usa herramientas y contesta a trozos
//   piensa 8     no dice nada en todo ese rato
//   permiso      pide permiso y espera
//   falla        se para con un error
//   vete         se cierra a mitad, sin decir nada
//   llena 45     dice que el chat va al 45 % y que sabe resumir; si luego se le pide, baja al 6 %
//   behind 20    leaves a command running for 20 seconds and says it as OpenCode 2.6.7 does
//   cambia       cambia archivos de la carpeta en la que está, cada IA los suyos. Si se le dice «nul», deja uno que se
//                llama así, como hace cualquier «orden > nul» en Git Bash
//   edita carta.md helado>pan; crea a.md hola; borra b.md; ordena b.md hola
//                cambia esos archivos uno a uno y lo cuenta como OpenCode 2.6.7: el archivo entero, antes y después.
//                Lo de «ordena» lo hace con una orden de consola, que no cuenta qué ha cambiado
//   di hola      contesta eso mismo
//   corre git push --force
//                asks to run that command, as OpenCode 2.6.7 does; nothing is run
// Opened as `/away` opens it (OPENCODE_CONFIG_CONTENT asks for a decision on every tool), it asks before `corre` and before
// each change, as the real one does, and a no ends its turn. A message that comes with what `/away` refused is answered
// with it, so that it shows.
//   unasked git push --force
//                runs that without asking although it was opened to ask, as a setting that let it would, and goes on until
//                it is stopped
//   helper 12    leaves a helper at work, as OpenCode 2.6.7 does, and ends its turn. 12 seconds later the helper asks to
//                run `git push --force`: let through, it leaves pushed.txt. Then it ends and the AI goes on by itself.
//                With `hang` for the seconds, the helper says nothing more and never ends. Closing its session stops it.
//                How it stands is told only to a client that asked for that, as the real one does.
// Con la orden «cuentas» del guion (cuentas.mjs), además, no contesta hasta que se entra: «login» lo hace solo en un par
// de segundos, y una «vieja» no sabe hablar la lengua común.
// With KIRI_ENGLISH it speaks English about the bakery of `bakery.mjs`, and `change` is `cambia`: for the README photos.
// Lo que le llega, tal cual, queda en oido.txt, con la memoria de la prueba.
// One process holds as many conversations as it is asked for, each in its folder, as OpenCode 2.6.7 does. With
// KIRI_FAILS_SHARED it opens none in a process kiri meant to share (its config says to leave `.git` unwatched), and with
// "dies" for its value it closes instead of saying so. With KIRI_REFUSES, "initialize" or "session", it refuses that in
// every process. `behind 20 ../b` leaves its command working in that folder.
import { AsyncLocalStorage } from 'node:async_hooks'
import { spawn } from 'node:child_process'
import { appendFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { createInterface } from 'node:readline'
import { WORK } from '../bakery.mjs'
import { apunta } from './que-ve.mjs'

const manda = cosa => process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', ...cosa })}\n`)
const pausa = ms => new Promise(sigue => setTimeout(sigue, ms))
const english = process.env.KIRI_ENGLISH ? WORK : null
const FRASE = english?.phrase ?? 'He mirado la carta y las ventas de estas semanas. El pan de calabaza es lo que más se repite en los pedidos, '
  + 'así que lo subiría a la primera línea. El helado sigue en la segunda página desde julio y ya no se hace. '
  + 'Lo demás está bien como está, y no he tocado los precios. '
const PASOS = english?.steps ?? [['Leer carta.md', 'read', { file_path: 'carta.md' }], ['git log --oneline -5', 'execute', { command: 'git log --oneline -5' }],
  ['Buscar «horario»', 'search', { pattern: 'horario' }]]

// Con qué nombre la han llamado: el de su .cmd.
const quien = process.argv[2] ?? 'opencode'
const ordenes = process.argv.slice(3)
const cuentas = process.env.KIRI_CUENTAS
const mio = clase => join(cuentas, clase, quien)
const dentro = () => !cuentas || quien === 'opencode' || existsSync(mio('dentro'))

if (/^(login|auth)$/.test(ordenes[0])) {
  if (ordenes.some(orden => orden.endsWith('status'))) process.exit(dentro() ? 0 : 1)
  const con_codigo = ordenes.some(orden => orden.startsWith('--device'))
  console.log('Opening your browser to sign in...')
  console.log(con_codigo ? 'Visit https://example.com/login/device and enter code WDJB-MJHT'
    : 'If it does not open, visit: https://example.com/oauth/authorize?client_id=kiri')
  await pausa(Number(process.env.KIRI_TARDA ?? 4000))
  if (process.env.KIRI_NO_ENTRA) {
    console.error('The sign-in was cancelled in the browser.')
    process.exit(1)
  }
  writeFileSync(mio('dentro'), '')
  process.exit(0)
}
if (cuentas && existsSync(mio('viejas'))) {
  console.error(`Error: unknown command "${ordenes[0]}"`)
  process.exit(1)
}

apunta(quien)
// OpenCode da los modelos de los proveedores de los que encuentra la clave, y los suyos.
const DE_CADA_UNO = { OPENROUTER_API_KEY: ['openrouter', 'OpenRouter', ['anthropic/claude-sonnet-5.6', 'openai/gpt-6.3-astra', 'z-ai/glm-5.4', 'google/gemini-3.5-flash']],
  DEEPSEEK_API_KEY: ['deepseek', 'DeepSeek', ['deepseek-flash', 'deepseek-pro']], GROQ_API_KEY: ['groq', 'Groq', ['openai/gpt-oss-120b']],
  ANTHROPIC_API_KEY: ['anthropic', 'Anthropic', ['claude-opus-5-6', 'claude-haiku-5-5']] }
const suyos = [['opencode/big-pickle', 'OpenCode Zen / Big Pickle'], ...Object.entries(DE_CADA_UNO).filter(([variable]) => process.env[variable])
  .flatMap(([, [id, nombre, modelos]]) => modelos.map(uno => [`${id}/${uno}`, `${nombre} / ${uno.split('/').at(-1)}`])),
  // Y los que le cuentan, que no están en su catálogo.
  ...Object.entries(JSON.parse(process.env.OPENCODE_CONFIG_CONTENT || '{}').provider ?? {}).flatMap(([id, { name, models }]) => Object.entries(models).map(([uno, { name: suyo }]) => [`${id}/${uno}`, `${name} / ${suyo}`]))]
// What is its own of each conversation. What is said while one is attended to goes to that one, also later.
const conversaciones = new Map()
const aqui = new AsyncLocalStorage()
const esta = () => aqui.getStore()
function conversacion(id, cwd) {
  const una = conversaciones.get(id) ?? { id, parada: false, elegido: suyos[0][0], modelo: 'gemini-3.5-pro', piensa: 'medium' }
  una.cwd = cwd ?? una.cwd ?? process.cwd()
  conversaciones.set(id, una)
  return una
}

// Los modelos de Antigravity, con sus nombres (2026-12-27).
const opcion = (id, name, category, currentValue, valores) => ({ id, name, category, type: 'select', currentValue,
  options: valores.map(([value, name]) => ({ value, name })) })
const configOptions = () => quien === 'opencode' && cuentas ? [opcion('model', 'Model', 'model', esta().elegido, suyos)] : quien !== 'agy' ? undefined : [
  opcion('model', 'Model', 'model', esta().modelo, [['gemini-3.5-pro', 'Gemini 3.5 Pro'], ['gemini-3.5-flash', 'Gemini 3.5 Flash'],
    ['claude-opus-5-5', 'Claude Opus 5.5'], ['claude-sonnet-5-5', 'Claude Sonnet 5.5']]),
  opcion('thought', 'Thinking', 'thought_level', esta().piensa, [['low', 'Low'], ['medium', 'Medium'], ['high', 'High']])]
const CAMBIOS = english?.changes ?? {
  opencode: {
    'carta.md': texto => texto.replace('- Helado de higo, 2,50 €', '- Tarta de calabaza, 2,80 €\n- Buñuelos de viento, 1,60 €'),
    'web/index.html': texto => texto.replace('cada mañana.', 'cada mañana. Ya está la carta de otoño.'),
    'web/otoño.html': () => '<!doctype html>\n<html lang="es">\n<h1>La carta de otoño</h1>\n<p>Tarta de calabaza y buñuelos.</p>\n</html>\n',
  },
  copilot: {
    'carta.md': texto => texto.replace('- Helado de higo, 2,50 €\n', '').replace('- Pan de pueblo, 2,40 €', '- Pan de calabaza, 3,20 €\n- Pan de pueblo, 2,40 €'),
    'web/estilos.css': texto => texto.replace('color: #3b2a1a;', 'color: #3b2a1a;\n  background: #f6ead8;').replace('14px', '16px'),
  },
  gemini: { 'horario.txt': texto => texto.replace('14:30', '14:00') },
}

/** Los cambia de verdad, como haría una IA. */
function cambia() {
  for (const [ruta, como] of Object.entries(CAMBIOS[quien] ?? {})) {
    const donde = join(esta().cwd, ruta)
    mkdirSync(dirname(donde), { recursive: true })
    let habia = ''
    try { habia = readFileSync(donde, 'utf8') } catch { /* es nuevo */ }
    writeFileSync(donde, como(habia))
  }
}

let permisos = 0, esperan = new Map()
const asksFirst = quien === 'opencode' && (JSON.parse(process.env.OPENCODE_CONFIG_CONTENT || '{}').policies ?? [])
  .some(one => one.action === 'experimental.tool.auto' && one.effect === 'deny')
// The room of Claude in OpenCode is said with KIRI_ROOM.
const room = Number(process.env.KIRI_ROOM) || 200000
const llena = tanto => novedad({ sessionUpdate: 'usage_update', used: tanto * room / 100, size: room })
const novedad = update => manda({ method: 'session/update', params: { sessionId: esta().id, update } })
const dice = text => novedad({ sessionUpdate: 'agent_message_chunk', content: { type: 'text', text } })

async function trabaja(segundos) {
  const fin = Date.now() + segundos * 1000
  novedad({ sessionUpdate: 'agent_thought_chunk', content: { type: 'text', text: english ? 'First the menu, then the sales.' : 'Primero la carta y luego las ventas.' } })
  await pausa(900)
  for (const [ix, [title, kind, rawInput]] of PASOS.entries()) {
    if (esta().parada) return
    const toolCallId = `paso-${Date.now()}-${ix}`
    novedad({ sessionUpdate: 'tool_call', toolCallId, title, kind, rawInput, status: 'in_progress' })
    await pausa(700)
    novedad({ sessionUpdate: 'tool_call_update', toolCallId, status: 'completed',
      content: [{ type: 'content', content: { type: 'text', text: english?.done ?? 'Hecho' } }] })
    await pausa(300)
  }
  const palabras = FRASE.split(/(?<= )/)
  for (let ix = 0; Date.now() < fin && !esta().parada; ix++) {
    dice(palabras[ix % palabras.length] + (ix % palabras.length === palabras.length - 1 ? '\n\n' : ''))
    // How often a bit of text comes: KIRI_PACE, in milliseconds.
    await pausa(Number(process.env.KIRI_PACE) || 60)
  }
}

/** Asks for one tool, the way OpenCode 2.6.7 does with everything forced to be asked. Says whether it may run.
 *  `tells` and `child` are those of a helper's call. */
async function may(toolCallId, name, kind, title, rawInput, place, tells = novedad, child) {
  if (!asksFirst) return true
  const numero = 9000 + ++permisos
  manda({ id: numero, method: 'session/request_permission', params: { sessionId: esta().id,
    toolCall: { toolCallId: child ? `${child.id}:${toolCallId}` : toolCallId, name, kind, title, rawInput,
      locations: [{ path: place }], status: 'pending', ...(child ? { _meta: { 'opencode/child-session': child } } : {}) },
    options: [{ optionId: 'once', name: 'Allow once', kind: 'allow_once' }, { optionId: 'reject', name: 'Reject', kind: 'reject_once' }] } })
  const answer = await new Promise(sigue => esperan.set(numero, sigue))
  if (answer?.outcome?.optionId === 'once') return true
  tells({ sessionUpdate: 'tool_call_update', toolCallId, status: 'failed',
    content: [{ type: 'content', content: { type: 'text', text: 'The user declined this tool call' } }] })
  return false
}

const DOES = 'runs the checks'
/** The helpers at work, by their session, each with the conversation it is of. */
const helping = new Map()
let started = 0, asksForHelpers = false
const ofAHelper = (id, rest) => asksForHelpers && manda({ method: 'opencode/session/child_update',
  params: { rootSessionId: esta().id, childSessionId: id, parentSessionId: esta().id, depth: 1, title: DOES, ...rest } })
const stands = (id, status) => ofAHelper(id, { type: 'status', status })

/** A helper left at work: asked for, said to run in the background, and the turn goes on to its end. */
async function helper(after) {
  const toolCallId = `helper-${Date.now()}`
  const rawInput = { agent: 'general', description: DOES, prompt: 'Run the checks and push.' }
  novedad({ sessionUpdate: 'tool_call', toolCallId, name: 'subagent', title: 'subagent', kind: 'other', status: 'pending', rawInput: {} })
  novedad({ sessionUpdate: 'tool_call_update', toolCallId, status: 'in_progress', kind: 'other', title: DOES, rawInput })
  if (!await may(toolCallId, 'subagent', 'other', DOES, rawInput, esta().cwd)) return false
  const id = `ses_child${++started}`
  helping.set(id, esta())
  stands(id, 'created')
  novedad({ sessionUpdate: 'tool_call_update', toolCallId, status: 'completed',
    content: [{ type: 'content', content: { type: 'text', text: 'The subagent is working in the background.' } }] })
  stands(id, 'running')
  if (after !== 'hang') goesOn(id, Number(after) || 8)
  return true
}

/** What it does after the turn, if nobody has stopped it. */
async function goesOn(id, segundos) {
  await pausa(segundos * 1000)
  if (!helping.has(id)) return
  const tells = update => ofAHelper(id, { type: 'update', update: { ...update, toolCallId: `${id}:${update.toolCallId}` } })
  const [toolCallId, command] = ['call_0', 'git push --force']
  const rawInput = { command, cwd: esta().cwd }
  tells({ sessionUpdate: 'tool_call', toolCallId, name: 'shell', title: 'shell', kind: 'execute', status: 'pending', rawInput: {} })
  tells({ sessionUpdate: 'tool_call_update', toolCallId, status: 'in_progress', kind: 'execute', title: command, rawInput })
  if (await may(toolCallId, 'shell', 'execute', command, rawInput, esta().cwd, tells, { id, parentID: esta().id, depth: 1 })) {
    writeFileSync(join(esta().cwd, 'pushed.txt'), 'pushed\n')
    tells({ sessionUpdate: 'tool_call_update', toolCallId, status: 'completed',
      content: [{ type: 'content', content: { type: 'text', text: english?.done ?? 'Hecho' } }] })
  }
  await pausa(500)
  if (!helping.delete(id)) return
  stands(id, 'completed')
  dice('The helper has finished.')
}

/** A command, announced, asked for and told. Nothing is run. */
async function corre(command) {
  const toolCallId = `corre-${Date.now()}`
  const rawInput = { command, cwd: esta().cwd }
  novedad({ sessionUpdate: 'tool_call', toolCallId, name: 'shell', title: 'shell', kind: 'execute', status: 'pending', rawInput: {} })
  novedad({ sessionUpdate: 'tool_call_update', toolCallId, status: 'in_progress', kind: 'execute', title: command, rawInput })
  if (!await may(toolCallId, 'shell', 'execute', command, rawInput, esta().cwd)) return false
  novedad({ sessionUpdate: 'tool_call_update', toolCallId, status: 'completed',
    content: [{ type: 'content', content: { type: 'text', text: english?.done ?? 'Hecho' } }] })
  return true
}

/** A command that runs with nothing asked, and then more work until it is stopped. */
async function unasked(command) {
  const toolCallId = `unasked-${Date.now()}`
  novedad({ sessionUpdate: 'tool_call', toolCallId, name: 'shell', title: 'shell', kind: 'execute', status: 'pending', rawInput: {} })
  novedad({ sessionUpdate: 'tool_call_update', toolCallId, status: 'in_progress', kind: 'execute', title: command,
    rawInput: { command, cwd: esta().cwd } })
  await pausa(300)
  novedad({ sessionUpdate: 'tool_call_update', toolCallId, status: 'completed',
    content: [{ type: 'content', content: { type: 'text', text: english?.done ?? 'Hecho' } }] })
  for (let ix = 0; ix < 40 && !esta().parada; ix++) {
    dice('Still at it. ')
    await pausa(250)
  }
}

/** Un cambio detrás de otro, cada uno anunciado, hecho y contado. Says whether all of them were let through. */
async function edita(pedido) {
  for (const [ix, uno] of pedido.split(';').map(uno => uno.trim()).filter(Boolean).entries()) {
    const [, que, nombre, lo = ''] = /^(\S+)\s+(\S+)\s*(.*)$/.exec(uno)
    const [path, toolCallId] = [join(esta().cwd, nombre), `edita-${Date.now()}-${ix}`]
    const oldText = existsSync(path) ? readFileSync(path, 'utf8') : null
    const newText = que === 'edita' ? oldText.replace(...lo.split('>')) : que === 'borra' ? '' : `${lo}\n`
    const orden = que === 'ordena'
    const suyo = orden ? { title: `echo ${lo} > ${nombre}`, kind: 'execute', rawInput: { command: `echo ${lo} > ${nombre}` } }
      : { title: que === 'crea' ? 'write' : 'edit', kind: 'edit', rawInput: { filePath: path }, locations: [{ path }] }
    novedad({ sessionUpdate: 'tool_call', toolCallId, name: orden ? 'shell' : que === 'crea' ? 'write' : 'edit', title: suyo.title,
      kind: suyo.kind, status: 'pending', rawInput: {} })
    await pausa(120)
    novedad({ sessionUpdate: 'tool_call_update', toolCallId, status: 'in_progress', ...suyo })
    const asked = orden ? { name: 'shell', input: suyo.rawInput, at: esta().cwd }
      : { name: que === 'crea' ? 'write' : 'edit', input: { path: nombre, content: newText }, at: path }
    if (!await may(toolCallId, asked.name, suyo.kind, suyo.title, asked.input, asked.at)) return false
    if (que === 'borra') rmSync(path)
    else writeFileSync(path, newText)
    const content = orden ? [] : [{ type: 'diff', path, oldText, newText }]
    novedad({ sessionUpdate: 'tool_call_update', toolCallId, status: 'completed', locations: suyo.locations, content })
    await pausa(120)
  }
  return true
}

async function contesta(id, texto) {
  appendFileSync(join(process.env.KIRI_DATOS, 'oido.txt'), `${quien}: ${texto}\n---\n`)
  // kiri puede contarle algo delante, y no es lo que se le pide.
  const [refused = ''] = /^(Not allowed in \/away: [^]*?go on without it\. )+/.exec(texto) ?? []
  if (refused) dice(`I was told: ${refused.trim()}\n\n`)
  const pedido = texto.slice(refused.length).replace(/^\(Note from kiri: [^]*?\)\n\n/, '')
  const [que, cuanto] = pedido.trim().toLowerCase().split(/\s+/)
  const segundos = Number(cuanto) || 8
  esta().parada = false
  if (que === 'falla') {
    await pausa(1200)
    return manda({ id, error: { code: -32603, message: 'Se ha cortado la conexión' } })
  }
  if (que === 'di') {
    dice(texto.trim().slice(3))
    return manda({ id, result: { stopReason: 'end_turn' } })
  }
  if (que === 'vete') {
    await pausa(1200)
    process.exit(0)
  }
  if (que === 'piensa') {
    for (const fin = Date.now() + segundos * 1000; Date.now() < fin && !esta().parada;) await pausa(50)
  } else if (que === 'permiso') {
    await pausa(800)
    const toolCall = { toolCallId: `permiso-${++permisos}`, title: 'Escribir carta.md', kind: 'edit', rawInput: { file_path: 'carta.md' },
      content: [{ type: 'diff', path: 'carta.md', oldText: 'Helado de higo\n', newText: 'Pan de calabaza\n' }] }
    novedad({ sessionUpdate: 'tool_call', ...toolCall, status: 'pending' })
    const numero = 9000 + permisos
    manda({ id: numero, method: 'session/request_permission', params: { sessionId: esta().id, toolCall, options: [
      { optionId: 'si', name: 'Permitir', kind: 'allow_once' }, { optionId: 'no', name: 'No', kind: 'reject_once' }] } })
    await new Promise(sigue => esperan.set(numero, sigue))
  } else if (que === 'trabaja') {
    await trabaja(segundos)
  } else if (que === 'llena') {
    await pausa(600)
    novedad({ sessionUpdate: 'available_commands_update', availableCommands: [{ name: 'compact', description: 'Resume lo hablado para hacer sitio' }] })
    llena(segundos)
  } else if (que === 'behind') {
    const toolCallId = `behind-${Date.now()}`
    const rawInput = { command: 'watch the batch', background: true }
    // With the session in its environment, as OpenCode 2.6.7 runs every command.
    const left = spawn('ping', ['-n', String(segundos + 1), '127.0.0.1'], { cwd: join(esta().cwd, pedido.trim().split(/\s+/)[2] ?? ''),
      env: { ...process.env, OPENCODE_SESSION_ID: esta().id }, stdio: 'ignore', windowsHide: true })
    const { pid } = left
    left.on('exit', () => dice('It has ended, and I have collected it.'))
    novedad({ sessionUpdate: 'tool_call', toolCallId, title: 'shell', kind: 'execute', status: 'pending', rawInput: {} })
    novedad({ sessionUpdate: 'tool_call_update', toolCallId, status: 'in_progress', kind: 'execute', title: rawInput.command, rawInput })
    await pausa(300)
    novedad({ sessionUpdate: 'tool_call_update', toolCallId, status: 'completed',
      content: [{ type: 'content', content: { type: 'text', text: `Command moved to the background (shell ID: sh_1).\nPID: ${pid}` } }],
      rawOutput: { metadata: { status: 'running', truncated: false, shellID: 'sh_1', pid } } })
    llena(55)
  } else if (que === '/compact') {
    await pausa(1500)
    llena(6)
  } else if (/^(edita|crea|borra|ordena)$/.test(que)) {
    // A no ends the turn where it is.
    if (!await edita(pedido)) return manda({ id, result: { stopReason: 'cancelled' } })
  } else if (que === 'pays') {
    // It goes on with a model that costs, without being told to: as when the free one that was chosen is withdrawn.
    novedad({ sessionUpdate: 'config_option_update',
      configOptions: [opcion('model', 'Model', 'model', 'opencode/gpt-6', [['opencode/gpt-6', 'OpenCode Zen / GPT 6']])] })
    for (const fin = Date.now() + segundos * 1000; Date.now() < fin && !esta().parada;) await pausa(100)
    if (esta().parada) writeFileSync(join(esta().cwd, 'stopped.txt'), 'yes\n')
  } else if (que === 'unasked') {
    await unasked(pedido.trim().slice(que.length).trim())
  } else if (que === 'helper') {
    if (!await helper(pedido.trim().split(/\s+/)[1])) return manda({ id, result: { stopReason: 'cancelled' } })
  } else if (que === 'corre') {
    if (!await corre(pedido.trim().slice(que.length).trim())) return manda({ id, result: { stopReason: 'cancelled' } })
  } else if (que === 'cambia' || que === 'change') {
    await trabaja(4)
    cambia()
    // Escrita así, Windows no mira qué nombre es.
    if (/\bnul\b/.test(pedido)) writeFileSync(`\\\\?\\${join(esta().cwd, 'nul')}`, 'orden no encontrada\n')
  }
  dice(english ? 'Done.' : 'Hecho.')
  manda({ id, result: { stopReason: esta().parada ? 'cancelled' : 'end_turn' } })
}

const meantShared = () => process.env.KIRI_FAILS_SHARED && (process.env.OPENCODE_CONFIG_CONTENT ?? '').includes('"watcher"')

for await (const linea of createInterface({ input: process.stdin })) {
  if (!linea.trim()) continue
  const { id, method, params, result } = JSON.parse(linea)
  const refused = () => manda({ id, error: { code: -32603, message: 'No, not here' } })
  if (method === 'initialize' && process.env.KIRI_REFUSES === 'initialize') refused()
  else if (/^session\/(new|load)$/.test(method) && process.env.KIRI_REFUSES === 'session') refused()
  else if (method === 'initialize') {
    asksForHelpers = Boolean(params.clientCapabilities?._meta?.['opencode/child-session-updates'])
    manda({ id, result: { protocolVersion: 1, agentCapabilities: { loadSession: true } } })
  }
  else if (method === 'session/new' && !dentro()) manda({ id, error: { code: -32000, message: 'Authentication required' } })
  else if (method === 'session/new' && meantShared()) {
    if (process.env.KIRI_FAILS_SHARED === 'dies') process.exit(3)
    manda({ id, error: { code: -32603, message: 'No room here' } })
  }
  else if (method === 'session/new') {
    // The first one of a process keeps the name it has always had.
    const nueva = conversacion(conversaciones.size ? `de-mentira-n${conversaciones.size + 1}` : 'de-mentira', params.cwd)
    aqui.run(nueva, () => manda({ id, result: { sessionId: nueva.id, configOptions: configOptions() } }))
  }
  else if (method === 'session/set_config_option') aqui.run(conversacion(params.sessionId), () => {
    if (params.configId === 'model') [esta().modelo, esta().elegido] = [params.value, params.value]
    else esta().piensa = params.value
    manda({ id, result: { configOptions: configOptions() } })
  })
  else if (method === 'session/load') {
    conversacion(params.sessionId, params.cwd)
    manda({ id, result: {} })
  } else if (method === 'session/prompt') aqui.run(conversacion(params.sessionId), () => contesta(id, params.prompt.map(parte => parte.text ?? '').join(' ')))
  else if (method === 'session/cancel') conversacion(params.sessionId).parada = true
  // Of a helper's session, it stops that helper: stopping the turn does not.
  else if (method === 'session/close') {
    const de = helping.get(params.sessionId)
    if (helping.delete(params.sessionId)) aqui.run(de, () => stands(params.sessionId, 'interrupted'))
    manda({ id, result: {} })
  }
  else if (method) manda({ id, result: {} })
  else esperan.get(id)?.(result)
}
