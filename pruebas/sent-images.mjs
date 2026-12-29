// Gives the message of the person, in what the pretend Claude wrote down, two images, as if they had been pasted: a
// script cannot paste without using the clipboard of whoever is at the computer. Also checks the tool's one was kept.
import { createHash } from 'node:crypto'
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

export default async function ({ datos }) {
  const kept = join(datos, 'images')
  if (!existsSync(kept) || readdirSync(kept).length !== 1) throw new Error('the image of the tool was not kept')
  const [name] = readdirSync(kept)
  const png = readFileSync(join(kept, name))
  if (createHash('sha256').update(png).digest('hex') !== name.split('.')[0]) throw new Error('kept under another sum')
  const talks = readdirSync(join(datos, 'cuentas', 'casa', '.claude', 'projects'), { recursive: true })
  const talk = join(datos, 'cuentas', 'casa', '.claude', 'projects', talks.find(file => file.endsWith('.jsonl')))
  const image = { type: 'image', source: { type: 'base64', media_type: 'image/png', data: png.toString('base64') } }
  const rows = readFileSync(talk, 'utf8').split('\n').map(row => {
    const said = row && JSON.parse(row)
    if (said?.type !== 'user' || said.message.content[0]?.text !== 'images') return row
    said.message.content = [image, image, ...said.message.content]
    return JSON.stringify(said)
  })
  writeFileSync(talk, rows.join('\n'))
}
