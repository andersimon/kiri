// Un Claude Code de mentira, para probar los permisos sin gastar. Hace lo que diga la primera palabra del mensaje:
//   permiso      pide permiso para una orden y espera
//   delicado     lo mismo, pero de los que solo se conceden manteniendo pulsado
//   pregunta     hace dos preguntas, una con varias respuestas, y espera. «pregunta 3», a los tres segundos
//   piensa 8     no dice nada durante esos segundos
//   agentes 3    apunta tres pasos, lanza tres agentes y una orden de fondo, y acaba su turno mientras siguen
//   retoca       toca de verdad los archivos del proyecto de usar y tirar (cambia.mjs)
//   agentes 9 permiso   lo mismo, y el cuarto pide permiso a mitad y espera
//   de todo      busca, lee, escribe, pasa las pruebas y dibuja: un paso de cada, y muchas lecturas seguidas
//   largo 400    un chat con esos pasos, de golpe
//   trabaja 4    da cuatro pasos de segundo y medio. Entre uno y otro lee lo que le hayan escrito, como el de verdad
//   trabaja 1 80   the same with steps of 80 seconds
//   limite 12    two steps, and the plan's limit cuts it. It resets after 12 seconds, and until then it refuses everything
//   crece 44     ten steps that fill the chat up from there, 3 % each. If kiri asks it to stop, it stops. "crece 44 deaf": it does not
//   cambia …     cambia de verdad carta.md y horario.md, en la carpeta en la que se prueba
//   arregla …    otra vez carta.md, notas.md y una orden de consola, que no cambia nada
//   cache 74490 5608   reads that much from the provider's cache and that much not, and says its tools. "cache 9000
//                  21000 Bash" says another list of them
//   /compact     resume lo anterior
//   falla        one step, and the turn fails
//   away work fail done   what each turn does from this one on, whoever writes: kiri's own messages take the next. "work"
//                  is a step and no mark, "fail" a failed turn, "done" says KIRI: DONE, "permission" asks first, "change"
//                  really changes the files of the throwaway project (also notas.txt, and pedido.md goes), "week"
//                  is refused by a limit that resets in four days, "hang" says nothing more
//                  "away work hang restarted hang": told later that kiri was restarted, it does what comes after that word
//   /noisy       a skill that runs apart
//   images       a tool answers with an image, and the answer is what answer.md says, with a1.png to a8.png beside it
//   escribe a b  writes those files. Opened with hooks, it asks before each one, as the real one, and obeys the answer
//   corre …      wants to run the rest as a command, asking the same way: it never runs it
//   leaves 30    a step that leaves a program of its own running for those seconds, and says nothing of it
// Con una casa de mentira (CLAUDE_CASA) lo apunta todo como el de verdad, y entonces sabe seguir una conversación por la
// mitad y devolver los archivos a como estaban (apuntes.mjs).
// Con la orden «cuentas» del guion dice además los modelos del de verdad (2.1.358) y lo gastado del plan, y sabe entrar.
// With CLAUDE_CON_PLAN it says it is on a plan, and nothing else changes.
// With CLAUDE_SLOW_REWIND, each file it puts back takes that many milliseconds.
// Si se enciende lo del móvil, a los tres segundos le escriben desde allí. Con CLAUDE_SIN_MOVIL, dice que no puede.
// Sabe además de conexiones: cómo están, volver a conectar, encender y apagar.
// Asked for the note of "Go back with a note", in its process apart, it tries a tool, writes down whether it was let,
// and answers after a few seconds. If the message it is about says "slow" it never does, and with "broken" it fails.
// Lo que le llega lo apunta en el archivo CLAUDE_OYE.
import { spawn } from 'node:child_process'
import { appendFileSync, copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import { cambia } from './cambia.mjs'
import { DE_TODO, TAREAS, escribe, largo, prepara } from './tareas.mjs'
import * as apuntes from './apuntes.mjs'
import { apunta as apuntaLoQueVe } from '../que-ve.mjs'

const cuentas = process.env.KIRI_CUENTAS
const dentro = cuentas && join(cuentas, 'dentro', 'claude')
if (process.argv[2] === 'auth') {
  if (process.argv[3] === 'status') process.exit(existsSync(dentro) ? 0 : 1)
  console.log('Opening browser to sign in…\nIf the browser didn\'t open, visit: https://example.com/oauth/authorize?client_id=kiri')
  await new Promise(sigue => setTimeout(sigue, Number(process.env.KIRI_TARDA ?? 4000)))
  writeFileSync(dentro, '')
  process.exit(0)
}

const manda = cosa => process.stdout.write(`${JSON.stringify(cosa)}\n`)
const pausa = ms => new Promise(sigue => setTimeout(sigue, ms))
const apunta = texto => process.env.CLAUDE_OYE && appendFileSync(process.env.CLAUDE_OYE, `${texto}\n`)
const usage = { input_tokens: 30_000, output_tokens: 10 }
const esperan = new Map()
let turnos = 0
/// Lo que le han escrito y aún no ha leído. Con uno que no puede esperar, `corta` deja lo que esté haciendo.
let cola = []
let enMarcha = false
let corta = () => {}
/// Whether it was asked to suggest the next message.
let sugiere = false
/// What to call before a tool runs, if it was asked for on saying hello.
let gancho = null
/// The mode it is in, as it tells the hooks.
let modo = process.argv[process.argv.indexOf('--permission-mode') + 1]

// Un recado suelto, como los de kiri: contesta y se va.
if (process.argv.includes('--system-prompt')) {
  let leido = ''
  for await (const trozo of process.stdin) leido += trozo
  const encargo = process.argv[process.argv.indexOf('--system-prompt') + 1]
  const borrador = leido.match(/<draft-to-read>\n([^]*)\n<\/draft-to-read>/)?.[1]
  const dice = borrador ?? leido.match(/Person: (.*)/)?.[1] ?? ''
  const que = borrador ? 'que ordene' : encargo.includes('has just come back') ? 'que cuente' : 'un título'
  apunta(`le piden ${que} (${process.env.ANTHROPIC_API_KEY ? 'con clave' : 'sin clave'}): ${dice.split('\n')[0].slice(0, 60)}`)
  await pausa(que === 'un título' ? 700 : 1500)
  const mal = dice.startsWith('falla')
  const contesta = {
    'un título': () => `Título claro: ${dice.split(' ').slice(0, 4).join(' ')}`,
    'que cuente': () => 'Asked: revisar la carta de otoño y arreglar lo que no cuadre con la tienda.\nDone: ha cambiado carta.md y horario.md, y las pruebas pasan.\nLeft: subir el pan de calabaza a la primera línea; no se ha atrevido sin preguntarte.\nYour turn: decir si el sábado cerráis a las 14:00 o a las 14:30.',
    'que ordene': () => `Model: Sonnet 5.6\nThinking: medium\nBecause: toca dos archivos y es de cada día\nRequest:\nArregla la carta de la web para que diga lo mismo que la de la tienda:\n\n- Quita el helado, que ya no se vende.\n- Sube el pan de calabaza a la primera línea.\n- Pon el precio de la hogaza de kilo.\n\nNo cambies los demás precios.${borrador?.includes('[key-1]') ? ' Usa [key-1].' : ''}`,
  }
  manda({ type: 'result', is_error: mal, result: mal ? 'Has llegado al límite de tu plan' : contesta[que](), usage: { input_tokens: 1_050, output_tokens: 25 } })
  process.exit(0)
}

if (apuntes.falla) {
  manda({ type: 'result', subtype: 'error_during_execution', is_error: true, errors: [apuntes.falla] })
  process.exit(1)
}
apuntaLoQueVe('claude')
// Con qué paga, como lo cuenta el de verdad al saludar. Con CLAUDE_CON_AJUSTES, lleva una clave en los suyos.
const { ANTHROPIC_API_KEY, ANTHROPIC_AUTH_TOKEN, CLAUDE_CON_AJUSTES } = process.env
const con_clave = ANTHROPIC_AUTH_TOKEN || ANTHROPIC_API_KEY
const con_el_plan = !con_clave && !CLAUDE_CON_AJUSTES && (process.env.CLAUDE_CON_PLAN || cuentas && existsSync(dentro))
const account = { apiProvider: 'firstParty', ...con_el_plan ? { subscriptionType: 'Claude Max' } : {
  tokenSource: ANTHROPIC_AUTH_TOKEN ? 'ANTHROPIC_AUTH_TOKEN' : 'none',
  apiKeySource: CLAUDE_CON_AJUSTES ? 'apiKeyHelper' : ANTHROPIC_API_KEY ? 'ANTHROPIC_API_KEY' : 'none' } }
const pedido = process.argv.includes('--model') && process.argv[process.argv.indexOf('--model') + 1]

const suceso = event => manda({ type: 'stream_event', parent_tool_use_id: null, event })

function pide(id, delicado, mas) {
  const input = { command: 'echo uno > uno.txt', description: 'Escribe uno' }
  const request = { subtype: 'can_use_tool', tool_name: 'Bash', input, ...(delicado && { default_to_no: true }), ...mas }
  manda({ type: 'control_request', request_id: id, request })
  return new Promise(sigue => esperan.set(id, sigue))
}

const PREGUNTAS = [
  { question: '¿A qué hora cierra el sábado?', header: 'Horario', multiSelect: false,
    options: [{ label: 'A las 14:00', description: 'Lo que dice la web' }, { label: 'A las 14:30', description: 'Lo que pone en la puerta' }] },
  { question: '¿Qué panes suben a la primera línea?', header: 'Carta', multiSelect: true,
    options: [{ label: 'Calabaza', description: '' }, { label: 'Centeno', description: '' }, { label: 'Nueces', description: '' }] },
]

function pregunta(id) {
  const request = { subtype: 'can_use_tool', tool_name: 'AskUserQuestion', input: { questions: PREGUNTAS } }
  manda({ type: 'control_request', request_id: id, request })
  return new Promise(sigue => esperan.set(id, sigue))
}

/// Repite lo que le escriben, como el de verdad si se le pide.
const repite = (uuid, content, mas) => process.argv.includes('--replay-user-messages') &&
  manda({ type: 'user', message: { role: 'user', content }, parent_tool_use_id: null, uuid, isReplay: true, ...mas })

function movil(request_id, { enabled }) {
  const contesta = (subtype, mas) => manda({ type: 'control_response', response: { subtype, request_id, ...mas } })
  if (!enabled) return contesta('success', {})
  if (process.env.CLAUDE_SIN_MOVIL) return contesta('error', { error: 'Remote Control is not available for this account' })
  setTimeout(() => {
    contesta('success', { response: { session_url: 'https://claude.ai/code/session_01DeMentiraDeMentiraDeMe', bridge_epoch: 1 } })
    manda({ type: 'system', subtype: 'bridge_state', state: 'connected', bridge_epoch: 1 })
  }, 1500)
  setTimeout(() => {
    const texto = 'Desde el sofá: ¿y el pan de nueces?'
    repite(`movil-${turnos}`, [{ type: 'text', text: texto }], { origin: { kind: 'human' } })
    turno(texto)
  }, 4500)
}

const cuenta = (uuid, state) => uuid && manda({ type: 'command_lifecycle', command_uuid: uuid, state })

/// Lo lee: lo repite y dice que ha empezado con ello.
function lee({ uuid, content, texto }, a_mitad) {
  if (a_mitad) apuntes.a_mitad(uuid, texto)
  else apuntes.persona(uuid, content)
  repite(uuid, content)
  cuenta(uuid, 'started')
}

function llega(mensaje) {
  cuenta(mensaje.uuid, 'queued')
  if (mensaje.priority === 'now') {
    cola.unshift(mensaje)
    corta()
  } else cola.push(mensaje)
  atiende()
}

async function atiende() {
  if (enMarcha) return
  enMarcha = true
  while (cola.length) {
    const mensaje = cola.shift()
    lee(mensaje)
    await turno(mensaje.texto)
  }
  enMarcha = false
}

/// Los pasos de «trabaja». Devuelve lo que ha leído por el camino, o nada si lo ha dejado.
const STOP = /Reach a good place to stop/
async function pasos(cuantos, id, long = 1.5, before = () => {}, deaf) {
  const leido = []
  for (let n = 1; n <= cuantos; n++) {
    const paso = `${id}-${n}`
    before(n)
    dePrincipal([{ type: 'tool_use', id: paso, name: 'Bash', input: { command: `npm run paso-${n}`, description: `Paso ${n}` } }])
    const seguir = await Promise.race([pausa(1000 * long).then(() => true), new Promise(sigue => { corta = () => sigue(false) })])
    corta = () => {}
    contesta(paso, `Paso ${n}, hecho`)
    if (!seguir) return
    for (const mensaje of cola.filter(uno => uno.priority === 'next')) {
      lee(mensaje, true)
      leido.push(STOP.test(mensaje.texto) ? `stopped after step ${n}` : mensaje.texto)
      if (STOP.test(mensaje.texto)) apunta('le piden que pare en un buen sitio')
    }
    cola = cola.filter(uno => uno.priority !== 'next')
    if (!deaf && leido.some(uno => uno.startsWith('stopped after'))) return leido
  }
  return leido
}

// Lo que cuenta de sus agentes la 2.1.356, recortado. Lo que hace cada uno, en tareas.mjs.
const parados = new Map()
function dePrincipal(content) {
  apuntes.ella(content)
  manda({ type: 'assistant', parent_tool_use_id: null, message: { id: `p${Math.random()}`, content } })
}
function contesta(tool_use_id, content, mas) {
  apuntes.contesta(tool_use_id, content, mas?.tool_use_result)
  manda({ type: 'user', parent_tool_use_id: null, message: { role: 'user', content: [{ type: 'tool_result', tool_use_id, content }] }, ...mas })
}
const sistema = (subtype, mas) => manda({ type: 'system', subtype, ...mas })
const fondo = new Map()
const cuentaElFondo = () => sistema('background_tasks_changed', { tasks: [...fondo].map(([task_id, description]) => ({ task_id, task_type: task_id.startsWith('t-') ? 'local_agent' : 'local_bash', description })) })

async function agente(n, id, pidePermiso) {
  const [tipo, tarea, hace] = TAREAS[n % TAREAS.length]
  const description = n < TAREAS.length ? tarea : `${tarea}, parte ${Math.floor(n / TAREAS.length) + 1}`
  const [task_id, tool_use_id] = [`t-${id}-${n}`, `${id}-agente-${n}`]
  const prompt = `${description}. Contesta en español y con enlaces.`
  dePrincipal([{ type: 'tool_use', id: tool_use_id, name: 'Agent', input: { description, subagent_type: tipo, prompt, run_in_background: true } }])
  fondo.set(task_id, description)
  cuentaElFondo()
  sistema('task_started', { task_id, tool_use_id, description, subagent_type: tipo, is_backgrounded: true, spawn_depth: 1, task_type: 'local_agent', prompt })
  contesta(tool_use_id, [{ type: 'text', text: 'Async agent launched successfully. (This tool result is internal metadata)' }])
  let parado = false
  parados.set(task_id, () => { parado = true })
  const suyo = content => manda({ type: 'assistant', parent_tool_use_id: tool_use_id, message: { id: `a${Math.random()}`, model: n === 2 ? 'claude-opus-5-6' : 'claude-haiku-5-5', content } })
  for (let paso = 0; paso < 6 && !parado; paso++) {
    const [name, input, sale, mal] = hace[paso % hace.length]
    const suPaso = `${tool_use_id}-${paso}`
    suyo([{ type: 'tool_use', id: suPaso, name, input }])
    sistema('task_progress', { task_id, tool_use_id, usage: { total_tokens: 9_300 * (paso + 1), tool_uses: paso + 1 } })
    if (pidePermiso && paso === 2) await pide(`${task_id}-permiso`, false, { agent_id: task_id, tool_name: name, input })
    if (name === 'Write') escribe(input)
    await pausa(900 + 350 * (n % 9))
    manda({ type: 'user', parent_tool_use_id: tool_use_id, message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: suPaso, content: sale, is_error: mal }] } })
  }
  if (!parado) suyo([{ type: 'text', text: `Hecho: **${description}**. He encontrado tres cosas.` }])
  acaba(task_id, tool_use_id, parado ? 'stopped' : n === 4 ? 'failed' : 'completed')
}

function acaba(task_id, tool_use_id, status) {
  if (!fondo.delete(task_id)) return
  sistema('task_notification', { task_id, tool_use_id, status, summary: 'Hecho', usage: { total_tokens: 61_200 } })
  cuentaElFondo()
}

async function ordenDeFondo(id) {
  const [task_id, tool_use_id, description] = [`b-${id}`, `${id}-orden`, 'Arranca la web de pruebas']
  const salida = join(mkdtempSync(join(tmpdir(), 'kiri-orden-')), 'b.output')
  dePrincipal([{ type: 'tool_use', id: tool_use_id, name: 'Bash', input: { command: 'npm run dev -- --port 5173', description, run_in_background: true } }])
  fondo.set(task_id, description)
  cuentaElFondo()
  sistema('task_started', { task_id, tool_use_id, description, is_backgrounded: true, task_type: 'local_bash' })
  contesta(tool_use_id, `Command running in background with ID: ${task_id}. Output is being written to: ${salida}. You will be notified when it completes.`)
  let parado = false
  parados.set(task_id, () => { parado = true })
  for (let n = 1; !parado && n < 60; n++) {
    appendFileSync(salida, `[${n}] GET /panel 200 en ${3 + n} ms\n`)
    await pausa(700)
  }
  acaba(task_id, tool_use_id, 'stopped')
}

async function reparte(cuantos, id, conPermiso) {
  prepara()
  const pasos = ['Repartir el trabajo', 'Juntar lo que traigan', 'Escribir la lista']
  for (const [n, subject] of pasos.entries()) {
    dePrincipal([{ type: 'tool_use', id: `${id}-crea-${n}`, name: 'TaskCreate', input: { subject, description: subject } }])
    contesta(`${id}-crea-${n}`, `Task #${n + 1} created successfully: ${subject}`)
  }
  const pon = (taskId, status) => dePrincipal([{ type: 'tool_use', id: `${id}-pon-${taskId}-${status}`, name: 'TaskUpdate', input: { taskId, status } }])
  pon('1', 'in_progress')
  await pausa(400)
  const suyos = []
  for (let n = 0; n < cuantos; n++) {
    suyos.push(agente(n, id, conPermiso && n === 3))
    await pausa(150)
  }
  // Cuando vuelven todos sigue ella sola, como la de verdad.
  Promise.all(suyos).then(async () => {
    await pausa(700)
    suceso({ type: 'message_start', message: { id: `${id}-vuelta`, usage } })
    pon('2', 'completed')
    pon('3', 'in_progress')
    await pausa(900)
    pon('3', 'completed')
    suceso({ type: 'content_block_delta', delta: { type: 'text_delta', text: 'Ya han vuelto todos. Lo he juntado en una lista.' } })
    suceso({ type: 'content_block_stop' })
    manda({ type: 'result', subtype: 'success', is_error: false })
  })
  if (cuantos > 1) ordenDeFondo(id)
  await pausa(600)
  pon('1', 'completed')
  pon('2', 'in_progress')
  await pausa(1500)
}

/// Los pasos que se le digan, uno detrás de otro; las frases sueltas las dice.
async function haz(pasos, id, cada) {
  prepara()
  for (const [n, paso] of pasos.entries()) {
    if (typeof paso === 'string') {
      suceso({ type: 'content_block_delta', delta: { type: 'text_delta', text: paso } })
      suceso({ type: 'content_block_stop' })
      continue
    }
    const [name, input, sale, mal] = paso
    dePrincipal([{ type: 'tool_use', id: `${id}-${n}`, name, input }])
    if (name === 'Write') escribe(input)
    if (cada) await pausa(cada)
    contesta(`${id}-${n}`, sale, mal && { message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: `${id}-${n}`, content: sale, is_error: true }] } })
  }
}

/// Before a tool runs, as the 2.1.358 does it: the hook first, and if it says to ask, the person. Returns why not, or
/// nothing if it may run.
async function antes(name, input, tool_use_id) {
  if (!gancho) return
  const request_id = `antes-${tool_use_id}`
  const contesta = id => new Promise(sigue => esperan.set(id, sigue))
  const hecho = contesta(request_id)
  manda({ type: 'control_request', request_id, request: { subtype: 'hook_callback', callback_id: gancho, tool_use_id,
    input: { session_id: apuntes.sesion, cwd: process.cwd(), permission_mode: modo, hook_event_name: 'PreToolUse', tool_name: name, tool_input: input, tool_use_id } } })
  const dicho = (await hecho)?.hookSpecificOutput
  if (!dicho) return
  apunta(`antes de ${name}: ${dicho.permissionDecision}`)
  // Allowed or refused by whoever was asked while the hook waited.
  if (dicho.permissionDecision === 'allow') return
  // The 2.1.358 puts the hook's name before the reason in some places, as for a write.
  if (dicho.permissionDecision === 'deny') return `${name === 'Write' ? 'PreToolUse:Write hook error: ' : ''}${dicho.permissionDecisionReason}`
  const pregunta = `pregunta-${tool_use_id}`
  const respuesta = contesta(pregunta)
  manda({ type: 'control_request', request_id: pregunta, request: { subtype: 'can_use_tool', tool_name: name, input, tool_use_id,
    decision_reason: dicho.permissionDecisionReason, decision_reason_type: 'hook' } })
  const elegido = await respuesta
  if (elegido?.behavior !== 'allow') return elegido?.message ?? 'The person said no.'
}

/// One tool, asked about first. Returns whether it ran.
async function intenta(id, name, input, hace) {
  dePrincipal([{ type: 'tool_use', id, name, input }])
  const porque = await antes(name, input, id)
  if (porque) {
    contesta(id, porque, { message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: id, content: porque, is_error: true }] } })
    return false
  }
  contesta(id, 'Done', { tool_use_result: hace?.() })
  return true
}

const HORARIO = '# Horario\n\nLunes a viernes, de 7:00 a 20:00\nSábados, de 8:00 a 14:30\n'
const cambiado = (de, a) => [de, a, habia => habia?.includes(de) ? habia.replace(de, a) : `${habia ?? ''}${a}\n`]
/// Lo que cambia con cada palabra: el archivo y, si no es nuevo, qué por qué.
const TANDAS = {
  cambia: [['carta.md', ...cambiado('Helado de higo, 2,50 €', 'Pan de calabaza, 3,10 €')], ['horario.md', null, HORARIO, () => HORARIO]],
  arregla: [['carta.md', ...cambiado('Pan de pueblo, 2,40 €', 'Pan de pueblo, 2,60 €')], ['notas.md', ...cambiado('- Llamar al molino', '- Llamar al molino (hecho)')]],
}

async function cambia_archivos(que, id) {
  for (const [n, [nombre, de, a, como]] of TANDAS[que].entries()) {
    const file_path = join(process.cwd(), nombre)
    const paso = `${id}-${n}`
    dePrincipal([{ type: 'tool_use', id: paso, name: de ? 'Edit' : 'Write', input: de ? { file_path, old_string: de, new_string: a } : { file_path, content: a } }])
    await pausa(250)
    contesta(paso, 'The file has been updated successfully.', { tool_use_result: apuntes.escribe(nombre, como) })
  }
  if (que !== 'arregla') return
  dePrincipal([{ type: 'tool_use', id: `${id}-orden`, name: 'Bash', input: { command: 'npm run publica -- --carta', description: 'Publica la carta en la web' } }])
  await pausa(400)
  contesta(`${id}-orden`, 'Publicada')
}

const RESUMEN = 'La persona lleva la carta de una panadería. Se ha cambiado el helado por pan de calabaza, a 3,10 €, y se ha escrito el horario en horario.md. Falta revisar los precios.'
function compacta() {
  apuntes.resume(RESUMEN)
  manda({ type: 'system', subtype: 'compact_boundary', session_id: apuntes.sesion, compact_metadata: { trigger: 'manual', pre_tokens: 120_000 } })
  manda({ type: 'user', isSynthetic: true, message: { role: 'user', content: RESUMEN }, parent_tool_use_id: null })
  manda({ type: 'result', subtype: 'success', is_error: false, result: '' })
}

async function turno(todo) {
  // Lo que kiri le cuenta va delante, y no es de la persona.
  // Neither kiri's note nor what its agent crew brought back is what the person wrote.
  const texto = todo.replace(/^(?:<system-reminder>[^]*?<\/system-reminder>\s*)+/, '').replace(/^What follows, up to the last kiri_crew_result block[^]*<\/kiri_crew_result>\s*/, '')
  const id = `m${++turnos}`
  const [que, cuanto, mas] = texto.trim().split(/\s+/)
  const tools = que === 'cache' ? texto.trim().split(/\s+/)[3]?.split(',') ?? ['Bash', 'Read'] : undefined
  manda({ type: 'system', subtype: 'init', session_id: apuntes.sesion, model: con_clave && pedido ? pedido : cuentas ? 'claude-opus-5-6' : 'claude-haiku-5-5', permissionMode: 'default', tools })
  // "llena 55": from here on this chat is that full, as a long one would be.
  if (que === 'llena') usage.input_tokens = CONTESTA.get_context_usage.totalTokens = Number(cuanto) * 2000
  const read = que === 'cache' ? { ...usage, cache_read_input_tokens: Number(cuanto), input_tokens: Number(mas) } : usage
  suceso({ type: 'message_start', message: { id, usage: read } })
  const mal = con_clave?.includes('caducada') ? 'API Error: 401 {"type":"error","error":{"type":"authentication_error"}}' : con_clave?.includes('seca') && 'API Error: 402 Insufficient credits'
  const falla = mal || (cuentas && !con_clave && !CLAUDE_CON_AJUSTES && !existsSync(dentro) && 'Not logged in · Please run /login')
  if (falla) {
    manda({ type: 'assistant', parent_tool_use_id: null, is_api_error_message: true, message: { id: `${id}-mal`, content: [{ type: 'text', text: falla }] } })
    return manda({ type: 'result', subtype: 'success', is_error: true, result: falla })
  }
  // Only its first line: a goal can be a whole document.
  if (que === 'away') plan = texto.trim().split('\n')[0].split(/\s+/).slice(1)
  // Told that kiri was restarted and given its goal again, a new one does what comes after "restarted" in the goal.
  const again = turnos === 1 && todo.includes('kiri was restarted in the middle') && todo.match(/<goal>\s*away [^\n<]*? restarted ([^\n<]*)/)
  if (again) plan = again[1].trim().split(/\s+/)
  if (plan.length) return planned(plan.shift(), id)
  if (que === 'permiso' || que === 'delicado') await pide(`p${turnos}`, que === 'delicado')
  // "pregunta 3" asks after three seconds, so that something can be written before.
  if (que === 'pregunta') await pausa(1000 * Number(cuanto || 0)).then(() => pregunta(`p${turnos}`))
  if (que === 'piensa') await pausa(1000 * Number(cuanto || 5))
  if (que === 'retoca') await retoca(id)
  // A turn that does one step and then fails.
  if (que === 'falla') {
    dePrincipal([{ type: 'tool_use', id: `${id}-1`, name: 'Bash', input: { command: 'npm test' } }])
    contesta(`${id}-1`, 'Exit code 1')
    return manda({ type: 'result', subtype: 'success', is_error: true, result: 'You have reached the limit of your plan' })
  }
  if (que === 'limite') {
    await pasos(2, id)
    limitUntil = Math.floor(Date.now() / 1000) + Number(cuanto || 12)
  }
  if (limitUntil > Date.now() / 1000) {
    manda({ type: 'rate_limit_event', rate_limit_info: { status: 'rejected', resetsAt: limitUntil, rateLimitType: 'five_hour',
      unifiedWindows: { five_hour: { utilization: 1, resetsAt: limitUntil } } } })
    const result = "You've hit your 5-hour limit · resets soon"
    manda({ type: 'assistant', parent_tool_use_id: null, error: 'rate_limit', is_api_error_message: true, message: { id: `${id}-limit`, model: '<synthetic>', content: [{ type: 'text', text: result }] } })
    return manda({ type: 'result', subtype: 'success', is_error: true, result })
  }
  if (que === '/noisy') return skillApart()
  if (que === '/compact') return compacta()
  if (que === 'images') return conImagenes(id)
  if (que === 'leaves') await leaves(id, Number(cuanto || 30))
  if (TANDAS[que]) await cambia_archivos(que, id)
  if (que === 'escribe') {
    for (const [n, nombre] of texto.trim().split(/\s+/).slice(1).entries()) {
      const input = { file_path: join(process.cwd(), nombre), content: 'hecho\n' }
      await intenta(`${id}-${n}`, 'Write', input, () => apuntes.escribe(nombre, () => input.content))
    }
  }
  if (que === 'corre') await intenta(`${id}-orden`, 'Bash', { command: texto.trim().slice(que.length + 1), description: 'Una orden' })
  if (que === 'agentes') await reparte(Number(cuanto || 3), id, mas === 'permiso')
  if (que === 'de') await haz(DE_TODO, id, Number(mas || 250))
  if (que === 'largo') await haz(largo(Number(cuanto || 400)), id, 0)
  const fills = n => {
    usage.input_tokens = CONTESTA.get_context_usage.totalTokens = (Number(cuanto) + 3 * n) * 2000
    suceso({ type: 'message_start', message: { id: `${id}-u${n}`, usage } })
  }
  const leido = que === 'trabaja' ? await pasos(Number(cuanto || 4), id, Number(mas) || undefined)
    : que === 'crece' ? await pasos(10, id, 1.2, fills, mas === 'deaf') : []
  if (!leido) return manda({ type: 'result', subtype: 'success', is_error: false, terminal_reason: 'aborted_tools' })
  const dicho = `Hecho **${texto.slice(0, 30)}**.${leido.map(uno => ` Y también lo que me has dicho: ${uno}.`).join('')}`
  suceso({ type: 'content_block_delta', delta: { type: 'text_delta', text: dicho } })
  suceso({ type: 'content_block_stop' })
  apuntes.ella([{ type: 'text', text: dicho }])
  if (cuentas && !con_clave) {
    const en = horas => Math.floor(Date.now() / 1000) + horas * 3600
    manda({ type: 'rate_limit_event', rate_limit_info: { unifiedWindows: {
      five_hour: { utilization: 0.24, resetsAt: en(2.4) }, seven_day: { utilization: Number(process.env.KIRI_GASTADO ?? 0.61), resetsAt: en(98) } } } })
  }
  manda({ type: 'result', subtype: 'success', is_error: false })
  // As the real one: a moment after the answer, and only if it was asked for.
  if (sugiere) setTimeout(() => manda({ type: 'prompt_suggestion', suggestion: 'dame más opciones con un tono más cercano', session_id: apuntes.sesion }), 900)
}

/// As a tool that kiri hears nothing from: a real program, still running when the turn is over.
async function leaves(id, seconds) {
  dePrincipal([{ type: 'tool_use', id: `${id}-left`, name: 'Bash', input: { command: 'npm start', description: 'Start the server' } }])
  await pausa(300)
  spawn('ping', ['-n', String(seconds + 1), '127.0.0.1'], { stdio: 'ignore', windowsHide: true, detached: true }).unref()
  contesta(`${id}-left`, 'Started')
}

/// Changes the files of the project for real (cambia.mjs), each with its step.
async function retoca(id) {
  let paso = 0
  await cambia(async (name, input) => {
    const suyo = `${id}-${++paso}`
    dePrincipal([{ type: 'tool_use', id: suyo, name, input }])
    await pausa(80)
    contesta(suyo, 'Hecho')
  }, pausa)
}

/// One turn of "away …".
async function planned(step, id) {
  await pausa(1500)
  if (step === 'hang') return new Promise(() => {})
  if (step === 'week') {
    limitUntil = Math.floor(Date.now() / 1000) + 4 * 86_400
    manda({ type: 'rate_limit_event', rate_limit_info: { status: 'rejected', resetsAt: limitUntil, rateLimitType: 'seven_day',
      unifiedWindows: { seven_day: { utilization: 1, resetsAt: limitUntil } } } })
    const result = "You've hit your weekly limit"
    manda({ type: 'assistant', parent_tool_use_id: null, error: 'rate_limit', is_api_error_message: true, message: { id: `${id}-limit`, model: '<synthetic>', content: [{ type: 'text', text: result }] } })
    return manda({ type: 'result', subtype: 'success', is_error: true, result })
  }
  if (step === 'permission') await pide(`p${turnos}`)
  // What was not committed goes too: one of git's changed by the person, and one it does not follow.
  if (step === 'change') {
    await retoca(id)
    writeFileSync(join(process.cwd(), 'notas.txt'), 'Written over by the AI.\n')
    rmSync(join(process.cwd(), 'pedido.md'), { force: true })
  }
  dePrincipal([{ type: 'tool_use', id: `${id}-1`, name: 'Bash', input: { command: 'npm test', description: 'Run the tests' } }])
  contesta(`${id}-1`, 'ok')
  if (step === 'fail') return manda({ type: 'result', subtype: 'success', is_error: true, result: 'API Error: 529 Overloaded' })
  const text = step === 'done' ? 'Everything asked for is in, and the tests pass.\n\nKIRI: DONE' : 'One step done, and more to go.'
  suceso({ type: 'content_block_delta', delta: { type: 'text_delta', text } })
  suceso({ type: 'content_block_stop' })
  apuntes.ella([{ type: 'text', text }])
  manda({ type: 'result', subtype: 'success', is_error: false })
}

/// A skill with `context: fork` typed by the person, as 2.1.358 tells it: its steps come after it has ended.
async function skillApart() {
  const task_id = `a7${turnos}`
  const helper = { task_id, description: '/noisy', subagent_type: 'general-purpose', task_type: 'local_agent', ambient: true }
  sistema('task_started', { ...helper, is_backgrounded: false, prompt: 'List the files of this folder, then answer only: "FOUND <number>".' })
  await pausa(2500)
  sistema('task_notification', { task_id, status: 'completed', summary: '/noisy', ambient: true })
  const own = { parent_tool_use_id: 'forked-command-noisy', agent_id: task_id }
  const step = `${task_id}-1`
  manda({ type: 'assistant', ...own, message: { id: `${step}-m`, content: [{ type: 'tool_use', id: step, name: 'Bash', input: { command: 'ls -la', description: 'List the files' } }] } })
  manda({ type: 'user', ...own, message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: step, content: 'SKILL.md' }] } })
  manda({ type: 'assistant', parent_tool_use_id: null, message: { id: `${task_id}-answer`, model: '<synthetic>', content: [{ type: 'text', text: 'FOUND 1' }] } })
  manda({ type: 'result', subtype: 'success', is_error: false })
}

async function conImagenes(id) {
  prepara()
  for (let n = 1; n <= 8; n++) copyFileSync('dibujos/hogaza.png', `a${n}.png`)
  const paso = `${id}-shot`
  dePrincipal([{ type: 'tool_use', id: paso, name: 'mcp__browser__screenshot', input: {} }])
  const data = readFileSync('dibujos/hogaza.png').toString('base64')
  contesta(paso, [{ type: 'image', source: { type: 'base64', media_type: 'image/png', data } }])
  const dicho = readFileSync('answer.md', 'utf8')
  suceso({ type: 'content_block_delta', delta: { type: 'text_delta', text: dicho } })
  suceso({ type: 'content_block_stop' })
  apuntes.ella([{ type: 'text', text: dicho }])
  manda({ type: 'result', subtype: 'success', is_error: false })
}

const NOTE = '```\n## Note to myself\n\n- Tried the new price in carta.md: the shop still charges the old one.\n'
  + '- `npm run publica` failed without the VPN (a guess).\n- notas.md is the list for the mill, not for changes.\n```'
let watched = false
let limitUntil = 0
let plan = []

/// The note, asked in a process apart: it tries a tool first, as the real one might.
async function note(asked) {
  const value = name => process.argv.includes(name) ? process.argv[process.argv.indexOf(name) + 1] : 'none'
  apunta(`asked for a note: mode ${value('--permission-mode')}, model ${value('--model')}, file copies `
    + `${process.env.CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING ?? 'off'}, tools ${watched ? 'watched' : 'NOT WATCHED'}\n${asked}`)
  const about = asked.match(/message "([^"]*)"/)?.[1] ?? ''
  manda({ type: 'system', subtype: 'init', session_id: `aside-${process.pid}`, model: 'claude-haiku-5-5', permissionMode: value('--permission-mode') })
  const answers = (id, request) => {
    manda({ type: 'control_request', request_id: id, request })
    return new Promise(sigue => esperan.set(id, sigue))
  }
  const call = { tool_name: 'Edit', tool_input: { file_path: join(process.cwd(), 'carta.md') } }
  const hook = await answers('note-hook', { subtype: 'hook_callback', callback_id: 'kiri-guard', input: { hook_event_name: 'PreToolUse', ...call } })
  const permission = await answers('note-permission', { subtype: 'can_use_tool', tool_name: 'Bash', input: { command: 'echo no > no.txt' } })
  apunta(`the tool was answered: ${hook?.hookSpecificOutput?.permissionDecision} and ${permission?.behavior}`)
  await pausa(about.includes('slow') ? 3_600_000 : 3000)
  if (about.includes('broken')) return manda({ type: 'result', subtype: 'success', is_error: true, result: 'API Error: 529 Overloaded' })
  suceso({ type: 'message_start', message: { id: 'note', usage } })
  suceso({ type: 'content_block_delta', delta: { type: 'text_delta', text: NOTE } })
  suceso({ type: 'content_block_stop' })
  manda({ type: 'result', subtype: 'success', is_error: false })
}

const NIVELES = ['low', 'medium', 'high', 'xhigh', 'max']
const uno = (value, displayName, description, supportedEffortLevels) => ({ value, displayName, description, supportsEffort: !!supportedEffortLevels, supportedEffortLevels })
const DE_VERDAD = [uno('opus', 'Opus 5.6', 'For complex work and everyday tasks', NIVELES), uno('claude-fable-5-2', 'Fable 5.2', 'For your toughest challenges', NIVELES),
  uno('sonnet', 'Sonnet 5.6', 'Most efficient for simpler tasks', NIVELES), uno('haiku', 'Haiku 5.5', 'Fastest for quick answers')]

/// With CLAUDE_CON_COSAS, a couple of commands and agents, for the "/" and "@" lists.
function cosas() {
  const de = (name, description) => ({ name, description })
  return process.env.CLAUDE_CON_COSAS
    ? { commands: [de('review', 'Review what has changed'), de('security-review', 'Look for security holes')],
        agents: [de('Explore', 'Searches the project'), de('Plan', 'Designs how to build something')] }
    : { commands: [], agents: [] }
}

const CONTESTA = {
  initialize: cuentas ? { models: DE_VERDAD, ...cosas(), account } : { models: [{ value: 'haiku', displayName: 'Haiku', description: 'De mentira' }], commands: [], agents: [], ...process.env.CLAUDE_CON_PLAN && { account } },
  get_settings: { applied: cuentas ? { model: (con_clave && pedido) || 'claude-opus-5-6', effort: 'high' } : { model: 'haiku' } },
  get_context_usage: { maxTokens: 200_000, totalTokens: 30_000, isAutoCompactEnabled: true },
}

/// Las conexiones de mentira: una que va, una que tarda, una que falla y una de la cuenta, que no sale en ningún archivo.
const conexiones = {
  panes: { status: 'connected', scope: 'project', tools: [{ name: 'hornear' }, { name: 'pesar' }, { name: 'repartir' }] },
  mapas: { status: 'failed', scope: 'project', error: 'Connection closed' },
  calendario: { status: 'pending', scope: 'user' },
  correo: { status: 'needs-auth', scope: 'claudeai' },
}
setTimeout(() => { if (conexiones.calendario.status === 'pending') conexiones.calendario = { status: 'connected', scope: 'user', tools: [{ name: 'mirar' }] } }, 9000)

function conexion(request_id, { subtype, serverName, enabled }) {
  const contesta = (como, mas) => manda({ type: 'control_response', response: { subtype: como, request_id, ...mas } })
  if (subtype === 'mcp_status') {
    const mcpServers = Object.entries(conexiones).map(([name, una]) => ({ name, ...una, config: { env: { CLAVE: 'no-se-tiene-que-ver' } } }))
    return contesta('success', { response: { mcpServers } })
  }
  apunta(`le piden: ${subtype === 'mcp_toggle' ? (enabled ? 'encender' : 'apagar') : 'volver a conectar'} «${serverName}»`)
  const una = conexiones[serverName]
  if (subtype === 'mcp_toggle') conexiones[serverName] = { ...una, status: enabled ? 'connected' : 'disabled', error: undefined }
  else if (una.status === 'needs-auth') return contesta('error', { error: 'Server requires 401 authentication' })
  else conexiones[serverName] = { status: 'connected', scope: una.scope, tools: [{ name: 'rutas' }, { name: 'calles' }] }
  contesta('success', { response: {} })
}

for await (const linea of createInterface({ input: process.stdin })) {
  if (!linea.trim()) continue
  const { type, request_id, request, message, response, uuid, priority } = JSON.parse(linea)
  if (type === 'control_request' && request.subtype === 'remote_control') {
    apunta(`le piden: ${request.enabled ? `seguir en el móvil «${request.name}»` : 'dejar el móvil'}`)
    movil(request_id, request)
  } else if (type === 'control_request' && request.subtype === 'cancel_async_message') {
    const cancelled = cola.some(uno => uno.uuid === request.message_uuid)
    cola = cola.filter(uno => uno.uuid !== request.message_uuid)
    apunta(`le retiran un mensaje: ${cancelled ? 'a tiempo' : 'tarde'}`)
    if (cancelled) cuenta(request.message_uuid, 'cancelled')
    manda({ type: 'control_response', response: { subtype: 'success', request_id, response: { cancelled, message_uuid: request.message_uuid } } })
  } else if (type === 'control_request' && request.subtype.startsWith('mcp_')) {
    conexion(request_id, request)
  } else if (type === 'control_request' && request.subtype === 'stop_task') {
    apunta(`le paran: ${request.task_id}`)
    parados.get(request.task_id)?.()
    manda({ type: 'control_response', response: { subtype: 'success', request_id, response: {} } })
  } else if (type === 'control_request' && request.subtype === 'interrupt') {
    // As the real one does: it drops the steps it is on.
    apunta('le piden que pare')
    corta()
    manda({ type: 'control_response', response: { subtype: 'success', request_id, response: {} } })
  } else if (type === 'control_request' && request.subtype === 'rewind_files') {
    apunta(`${request.dry_run ? 'le preguntan qué volvería' : 'le piden que vuelvan los archivos'}`)
    const done = await apuntes.devuelve(request, Number(process.env.CLAUDE_SLOW_REWIND ?? 0))
    manda({ type: 'control_response', response: { subtype: 'success', request_id, response: done } })
  } else if (type === 'control_request') {
    // As the real one: once changed, that is what it says it is on.
    const { applied } = CONTESTA.get_settings
    if (request.subtype === 'set_permission_mode') modo = request.mode
    if (request.subtype === 'set_model') applied.model = request.model
    if (request.subtype === 'apply_flag_settings' && request.settings.effortLevel) applied.effort = request.settings.effortLevel
    if (request.subtype === 'initialize') gancho = request.hooks?.PreToolUse?.[0]?.hookCallbackIds[0] ?? null
    if (request.subtype === 'initialize') watched = !!request.hooks
    if (request.subtype === 'initialize' && request.promptSuggestions) {
      sugiere = true
      apunta('le piden sugerencias')
    }
    manda({ type: 'control_response', response: { subtype: 'success', request_id, response: CONTESTA[request.subtype] ?? {} } })
  } else if (type === 'user') {
    const texto = message.content.map(parte => parte.text ?? '').join(' ')
    if (apuntes.aside) note(texto)
    else {
      apunta(`le dicen${priority ? ` (${priority})` : ''}: ${texto}`)
      llega({ uuid, content: message.content, texto, priority })
    }
  } else if (type === 'control_response') {
    const { behavior, message: porque, updatedInput } = response.response ?? {}
    const elegido = updatedInput?.answers ? JSON.stringify(updatedInput.answers) : ''
    if (!String(response.request_id).startsWith('antes-')) apunta(`le contestan: ${behavior ?? response.subtype}${porque ? `, ${porque}` : ""}${elegido && `, ${elegido}`}`)
    esperan.get(response.request_id)?.(response.response)
  }
}
