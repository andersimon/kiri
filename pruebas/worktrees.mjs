// Makes a worktree of a script's project, from outside kiri, as another program would: `two` the first time, `three` the
// next, beside the project.
import { execFileSync } from 'node:child_process'
import { existsSync } from 'node:fs'
import { join } from 'node:path'

export default function ({ datos }) {
  const name = existsSync(join(datos, 'panaderia-two')) ? 'three' : 'two'
  execFileSync('git', ['-C', join(datos, 'panaderia'), 'worktree', 'add', '-q', '-b', name, join(datos, `panaderia-${name}`)])
}
