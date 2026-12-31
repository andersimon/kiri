// Leaves in the throwaway memory of a script what kiri takes up the next time it is opened: a long goal for one chat,
// carry on for two more, one of them paid with a key, and a chat that is not there.
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

export default function ({ datos }) {
  const goal = join(datos, 'PROMPT.MD')
  writeFileSync(goal, `away work done done\n\n${'The whole request goes on for a long while. '.repeat(320)}\nTHE END\n`)
  const asked = { written: Math.floor(Date.now() / 1000), away: { thread: 4, goal }, carry_on: [2, 3, 99] }
  writeFileSync(join(datos, 'after-restart.json'), `﻿${JSON.stringify(asked)}`)
}
