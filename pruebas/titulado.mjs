// Waits until Lup has saved the title the wolf gave the first thread, and fails if it never does: a sidebar row can't be
// found by its label. Used by guiones/titulos.txt.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'

const WANTED = 'Título claro: hola, el lateral tarda'

export default async function ({ datos, pausa }) {
  const title = () => JSON.parse(readFileSync(join(datos, 'memoria.json'), 'utf8')).hilos[0].titulo
  const limit = Date.now() + 20_000
  while (title() !== WANTED && Date.now() < limit) await pausa(200)
  assert.equal(title(), WANTED)
}
