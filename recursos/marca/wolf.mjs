// The shapes of the wolf and how its face moves, on a grid of 64. `dibuja.mjs` makes the files with them and
// `discord.mjs` the moving pictures. In the program it moves in `src/efectos/lobo.rs`, with these same numbers.
//
// It looks at you head on, with one half-shut eye under a heavy brow, and the rest of the face in shadow.
export const BLUE = '#2B66FF', WHITE = '#fff', BLACK = '#000'
const n = (x) => +x.toFixed(2)

// Each side of the face in one piece, the left one without its brow, which moves.
export const LEFT = 'M13.52 1.28 L25.68 14.96 L17.28 24.16 L15.12 29.28 L18.32 35.04 C19.2 36.8 20.8 38.08 22.8 38.4 L25.68 38.88 L27.04 41.92 L26.08 51.68 L27.36 54.72 L30.48 56.48 L30.48 57.84 L25.92 59.04 L22.8 56 L21.04 46.48 L17.36 43.04 L19.44 49.12 C16.24 45.76 12 43.2 7.76 42.24 L10.8 37.2 L4.72 38.64 L10.96 25.2 C9.28 17.04 10.24 7.84 13.52 1.28 Z'
export const RIGHT = 'M50.48 1.28 L38.32 14.96 L49.44 28.24 L45.84 35.04 C44.88 36.8 43.2 38.08 41.2 38.4 L38.32 38.88 L36.96 41.92 L37.92 51.68 L36.64 54.72 L33.52 56.48 L33.52 57.84 L38.08 59.04 L41.2 56 L42.96 46.48 L46.64 43.04 L44.56 49.12 C47.76 45.76 52 43.2 56.24 42.24 L53.2 37.2 L59.28 38.64 L53.04 25.2 C54.72 17.04 53.76 7.84 50.48 1.28 Z'
export const EAR_LEFT = 'M14.4 6.64 L20.56 16.08 L13.84 22.32 C12.4 17.04 12.72 11.04 14.4 6.64 Z'
export const EAR_RIGHT = 'M49.6 6.64 L43.44 16.08 L50.16 22.32 C51.6 17.04 51.28 11.04 49.6 6.64 Z'
export const CHIN = 'M32 59.28 L36.72 60.56 L35.76 61.76 C33.44 63.04 30.56 63.04 28.24 61.76 L27.28 60.56 Z'
// The whole head with the forehead closed: what hides whatever passes behind it.
export const OUTLINE = 'M13.52 1.28 L25.68 14.96 L38.32 14.96 L50.48 1.28 C53.76 7.84 54.72 17.04 53.04 25.2 L59.28 38.64 L53.2 37.2 L56.24 42.24 C52 43.2 47.76 45.76 44.56 49.12 L46.64 43.04 L42.96 46.48 L41.2 56 L38.08 59.04 L35.76 61.76 C33.44 63.04 30.56 63.04 28.24 61.76 L25.92 59.04 L22.8 56 L21.04 46.48 L17.36 43.04 L19.44 49.12 C16.24 45.76 12 43.2 7.76 42.24 L10.8 37.2 L4.72 38.64 L10.96 25.2 C9.28 17.04 10.24 7.84 13.52 1.28 Z'

export const BROW = [[17.28, 24.16], [30.56, 30.8], [28.64, 34.64], [15.12, 29.28], [13.04, 28.64], [15.04, 25.04]]
/** What the brow turns on, and how the lid slants when nothing moves. */
export const HINGE = [15.4, 26.8], SLANT = Math.atan(.381)
export const EYE = { at: [23.04, 34], iris: 3.76, pupil: 1.6, lid: 1.9, shut: .7 }
// For 32 px and less.
export const SMALL_BROW = [[17, 22.4], [32.6, 29.8], [29.8, 35], [15.12, 29.28], [12, 28], [14, 23]]
export const SMALL_EYE = { at: [22.6, 34], iris: 5, pupil: 0, lid: 2.4, shut: .7 }

/** The faces. `lift` and `tilt` move the brow, up and in degrees; `open` is how far above the middle of the iris the
 *  lid stops; `x` and `y`, where it looks; `lids`, 1 open and 0 shut. */
export const CALM = { lift: 0, tilt: 0, open: 0, x: 0, y: 0, lids: 1 }
export const FACES = {
  calm: CALM,
  awake: { ...CALM, lift: 1.3, tilt: -6, open: 2.2 },
  left: { ...CALM, lift: .3, open: .7, x: -1.2 },
  right: { ...CALM, lift: .3, open: .7, x: 1.6 },
  wink: { ...CALM, tilt: 2, lids: 0 },
  failed: { ...CALM, lift: -1.2, tilt: 5, open: -.9, y: .5 },
}

const polygon = (points, ink) => `<path d="M${points.map((p) => p.map(n).join(' ')).join(' L')} Z" fill="${ink}"/>`

export function brow(face, ink, shape = BROW) {
  const a = face.tilt * Math.PI / 180, [cos, sin] = [Math.cos(a), Math.sin(a)]
  return polygon(shape.map(([x, y]) => {
    const [dx, dy] = [x - HINGE[0], y - HINGE[1]]
    return [HINGE[0] + dx * cos - dy * sin, HINGE[1] + dx * sin + dy * cos - face.lift]
  }), ink)
}

/** The lid and the pupil are black on black and on white: on white, that is what makes it an eye. */
export function eye(face, ink, eye = EYE) {
  const a = SLANT + face.tilt * Math.PI / 180, [cos, sin] = [Math.cos(a), Math.sin(a)]
  const [cx, cy] = [eye.at[0] + face.x, eye.at[1] + face.y]
  // `u` goes along the lid and `v` down from it. Shutting it squashes everything towards one line.
  const put = (u, v) => { const w = eye.shut + (v - eye.shut) * face.lids; return [cx + u * cos - w * sin, cy + u * sin + w * cos] }
  const slice = (r, from, to) => {
    const [top, bottom] = [Math.max(from, -r), Math.min(to, r)]
    if (bottom - top < .05) return null
    const heights = Array.from({ length: 17 }, (_, k) => { const g = Math.asin(top / r), h = Math.asin(bottom / r); return r * Math.sin(g + (h - g) * k / 16) })
    const half = (v) => Math.sqrt(Math.max(0, r * r - v * v))
    return [...heights.map((v) => put(half(v), v)), ...heights.reverse().map((v) => put(-half(v), v))]
  }
  const out = []
  if (face.lids > .08) {
    const lid = -face.open
    for (const [shape, colour] of [[slice(eye.iris, lid - eye.lid, lid + .02), BLACK], [slice(eye.iris, lid, 9), BLUE], [eye.pupil && slice(eye.pupil, lid, 9), BLACK]]) if (shape) out.push(polygon(shape, colour))
  }
  // Shut, a line is left.
  const line = Math.max(0, 1 - face.lids / .35) * 1.15
  if (line > .05) {
    const us = Array.from({ length: 13 }, (_, k) => -1 + k / 6), w = eye.iris * 1.05
    const at = (u, side) => { const v = eye.shut + 1.1 * (1 - u * u) + side * line / 2 * Math.sqrt(1 - u * u * .92); return [cx + u * w * cos - v * sin, cy + u * w * sin + v * cos] }
    out.push(polygon([...us.map((u) => at(u, -1)), ...us.reverse().map((u) => at(u, 1))], ink))
  }
  return out
}

const shape = (d, ink) => `<path d="${d}" fill="${ink}"/>`
const hollow = (d, hole, ink) => `<path d="${d} ${hole}" fill="${ink}" fill-rule="evenodd"/>`
/** The head without brow or eye. The eye goes behind it and behind the brow, which cover what sticks out. */
export const head = (ink) => [hollow(LEFT, EAR_LEFT, ink), hollow(RIGHT, EAR_RIGHT, ink), shape(CHIN, ink)]
export const big = (face, ink) => [...eye(face, ink), ...head(ink), brow(face, ink)]
/** For 32 px and less: whole ears, cheeks without the inner cut, a thicker brow and a bigger eye. */
const CUTS = [[' L17.36 43.04 L19.44 49.12 C16.24 45.76 12 43.2 7.76 42.24 L10.8 37.2 L4.72 38.64', ' L19.8 46.6 L3.4 38.4'], [' L46.64 43.04 L44.56 49.12 C47.76 45.76 52 43.2 56.24 42.24 L53.2 37.2 L59.28 38.64', ' L44.2 46.6 L60.6 38.4']]
export const small = (face, ink) => [...eye({ ...face, x: 0, y: 0 }, ink, SMALL_EYE), ...[LEFT.replace(...CUTS[0]), RIGHT.replace(...CUTS[1]), CHIN].map((d) => shape(d, ink)), brow(face, ink, SMALL_BROW)]
/** What goes behind the one that looks over the box: the whole head with an edge, in the colour of the background, so
 *  that what passes behind does not stick to it. The program paints it itself, with these same numbers. */
export const behind = (back) => `<path d="${OUTLINE}" fill="${back}" stroke="${back}" stroke-width="5" stroke-linejoin="round"/>`
