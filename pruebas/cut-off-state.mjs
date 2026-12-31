// Says what kiri has written down of a script's chats, and what it has in its stand-in for the start-up list of Windows.
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

export default function ({ datos }) {
  const said = name => existsSync(join(datos, name)) ? readFileSync(join(datos, name), 'utf8') : '(nothing)'
  console.log(`At sign-in: ${said('startup.txt')}`)
  if (!existsSync(join(datos, 'at-work.json'))) return console.log('Written down: (nothing)')
  const { closed_by_person, chats } = JSON.parse(said('at-work.json'))
  const short = Object.entries(chats).map(([id, one]) => `${id}: turn ${one.turn}, away ${!!one.away}, tries ${one.tries}, ` +
    `limit ${!!one.limit}, offer ${one.offer?.why ?? '-'}`)
  console.log(`Written down (closed by the person: ${closed_by_person}):\n  ${short.join('\n  ') || '(no chat)'}`)
}
