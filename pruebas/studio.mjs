// Fake fal.ai and Runware, on this computer: a script can make shots without a key and without spending. The kiri built for the
// scripts sends everything it asks of the internet here (see `claves/red.rs`).
//
//   studio {"key":true,"looks":3,"send":[422,{"detail":"no"}]}
//
// `key`: fal's key is already there. `looks`: how many times it says it is still at it before it is done. `lost`: how many times,
// before that, it says it knows of no such shot. `slow`: how many milliseconds it takes to say a price. `send`: what it answers
// when it is sent a shot, instead of taking it; with "hang up", it takes it and says nothing. Any key with "good" in it will do.
// What it is asked is left in `studio-heard.txt`, one line each. The clip is made with ffmpeg; without it there is none.
import { execFileSync } from 'node:child_process'
import { appendFileSync, existsSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { join } from 'node:path'

const RATES = [['480p', 0.05], ['768p', 0.04], ['1080p', 0.2], ['Text/Image to Video · 720p', 0.10237], ['Text/Image to Video · 1080p', 0.20582], ['720p · with audio', 0.1], ['1080p · with audio', 0.12]]
const CARD = { info: { 'x-pricing': { currency: 'USD', rates: RATES.map(([label, amount]) => ({ label, amount, unit: 'durationSecond' })) } } }

export async function studio(datos, { key = true, looks = 3, lost = 0, slow = 0, send, stray = false } = {}) {
  const clip = join(datos, 'fake-clip.mp4')
  // Something that changes along the way, to see that the frames are of different moments.
  execFileSync('ffmpeg', ['-hide_banner', '-loglevel', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=832x480:r=24:d=5', '-f', 'lavfi', '-i', 'sine=330:d=5', '-pix_fmt', 'yuv420p', '-shortest', clip])
  const still = join(datos, 'fake-still.png')
  execFileSync('ffmpeg', ['-hide_banner', '-loglevel', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=1344x768', '-frames:v', '1', still])
  const [asked, heard] = [new Map(), join(datos, 'studio-heard.txt')]
  let made = 0
  const server = createServer((asks, says) => {
    const pieces = []
    asks.on('data', piece => pieces.push(piece))
    asks.on('end', () => {
      const [, who, ...rest] = asks.url.split('/')
      const [path, body] = [`/${rest.join('/')}`, Buffer.concat(pieces).toString()]
      const answer = (status, what) => says.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(what))
      const sent = asks.method === 'POST' && body ? JSON.parse(body) : undefined
      const short = sent && JSON.stringify(sent, (_, value) => (typeof value === 'string' && value.startsWith('data:') ? `${value.slice(0, 22)}…` : value))
      appendFileSync(heard, `${asks.method} ${who}${path}${short ? ` ${short}` : ''}\n`)
      if (who === 'runware.ai') return answer(200, CARD)
      // RunPod with one machine of kiri's on that kiri has not written down, and that will not be deleted.
      if (who === 'api.runpod.io' && stray) {
        const pod = { id: 'pod123abc', name: 'kiri-00000000-0000-4000-8000-000000000001', status: 'RUNNING', cost: 0.89, gpu: { id: 'NVIDIA GeForce RTX 4090' }, disk: 62 }
        if (asks.method === 'DELETE') return answer(500, { detail: 'Not now' })
        return answer(200, path.startsWith('/v2/pods/') ? pod : { pods: [pod] })
      }
      if (who.endsWith('fal.media') && path.endsWith('.png')) {
        const picture = readFileSync(still)
        return says.writeHead(200, { 'content-type': 'image/png', 'content-length': picture.length }).end(picture)
      }
      if (who.endsWith('fal.media')) {
        const film = readFileSync(clip)
        return says.writeHead(200, { 'content-type': 'video/mp4', 'content-length': film.length }).end(film)
      }
      if (who === 'api.fal.ai') {
        const { duration, resolution } = sent.items[0].input
        // Seedance 2.6 is ten times dearer than the rest.
        const [draft, master] = sent.items[0].endpoint_id.includes('seedance-2.6/') ? [0.50544, 1.24416] : [0.05, 0.2]
        const total = (duration * (resolution === '1080p' ? master : draft)).toFixed(9)
        return setTimeout(() => answer(200, { currency: 'USD', confidence: 'exact', cost_total: total, items: [{ status: 'complete' }] }), slow)
      }
      if (who !== 'queue.fal.run') return answer(404, { detail: 'Not here' })
      if (!(asks.headers.authorization ?? '').includes('good')) return answer(401, { detail: 'No user found for that key' })
      if (asks.method === 'POST') {
        if (send === 'hang up') return asks.socket.destroy()
        if (send) return answer(...send)
        made += 1
        const id = `00000000-0000-4000-8000-${String(made).padStart(12, '0')}`
        asked.set(id, 0)
        return answer(200, { request_id: id, seed: 7 })
      }
      const id = path.split('/requests/')[1]?.split('/')[0]
      if (!asked.has(id)) return answer(404, { detail: 'Request not found' })
      if (asks.method === 'PUT') return asked.delete(id) && answer(202, { status: 'CANCELLATION_REQUESTED' })
      if (path.endsWith('/status')) {
        const n = asked.get(id)
        asked.set(id, n + 1)
        if (n < lost) return answer(404, { detail: 'Request not found' })
        if (n >= lost + looks) return answer(200, { status: 'COMPLETED' })
        return answer(202, n === lost ? { status: 'IN_QUEUE', queue_position: 2 } : { status: 'IN_PROGRESS' })
      }
      return answer(200, { video: { url: 'https://v3.fal.media/files/clip.mp4' }, images: [{ url: 'https://v3.fal.media/files/still.png' }], seed: 7 })
    })
  })
  await new Promise(goes => server.listen(0, '127.0.0.1', goes))
  server.unref()
  const store = join(datos, 'almacen-de-mentira.json')
  const keys = existsSync(store) ? JSON.parse(readFileSync(store, 'utf8')) : {}
  if (key) keys['kiri/clave/studio-fal'] = 'a-good-invented-key-7K2f'
  if (stray) keys['kiri/clave/runpod'] = 'rpa_an-invented-key'
  writeFileSync(store, JSON.stringify(keys))
  return { KIRI_INTERNET: `http://127.0.0.1:${server.address().port}` }
}
