// Leaves what kiri is asked to take up as it opens next: chat 3 to carry on, though it was also cut off.
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

export default function ({ datos }) {
  writeFileSync(join(datos, 'after-restart.json'), JSON.stringify({ written: Math.floor(Date.now() / 1000), carry_on: [3] }))
}
