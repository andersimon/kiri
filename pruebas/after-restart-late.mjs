// What kiri was asked to take up, left from ten minutes ago: the two chats it names have been used since.
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

export default function ({ datos }) {
  const asked = { written: Math.floor(Date.now() / 1000) - 600, carry_on: [2, 3] }
  writeFileSync(join(datos, 'after-restart.json'), JSON.stringify(asked))
}
