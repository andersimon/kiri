// A pretend server that an answer points at, in every way an answer can show an image. Drawing it must ask it nothing.
// The script before has written answer.md with {PORT} as `48917`.
import { createServer } from 'node:http'

export default async function ({ manda, pausa }) {
  const asked = []
  const server = createServer((request, response) => {
    asked.push(request.url)
    response.end()
  })
  await new Promise(go => server.listen(48917, '127.0.0.1', go))
  // That it does count: otherwise a silent server would prove nothing.
  await fetch('http://127.0.0.1:48917/control')
  await manda('type images')
  await manda('key enter')
  await pausa(5000)
  await manda('screenshot 01-answer.png')
  server.close()
  if (asked.join() !== '/control') throw new Error(`the server was asked for: ${asked.join(', ')}`)
  console.log('Bien: the server was asked nothing')
}
