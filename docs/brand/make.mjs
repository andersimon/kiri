// Makes the brand book, one file with everything inside: node docs/brand/make.mjs
//
// Colors, sizes and times come from TOKENS.json and the drawings from assets/brand/: nothing is written twice.
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const HERE = path.dirname(fileURLToPath(import.meta.url))
const ROOT = path.join(HERE, '..', '..')
const read = (...at) => fs.readFileSync(path.join(...at), 'utf8')
const T = JSON.parse(read(HERE, 'TOKENS.json'))
const base64 = (...at) => fs.readFileSync(path.join(...at)).toString('base64')
const font = weight => `@font-face{font-family:Madefor;font-weight:${weight};src:url(data:font/ttf;base64,${base64(ROOT, 'recursos', 'letras', `WixMadeforText-normal-${weight}.ttf`)})}`
const code = `@font-face{font-family:Cascadia;src:url(data:font/ttf;base64,${base64(ROOT, 'recursos', 'letras', 'CascadiaMono-normal-400.ttf')})}`

const inline = (name, css, extra = '') => read(ROOT, 'assets', 'brand', name).replace(/\n\s*/g, '').replace('<svg ', `<svg class="${css}" ${extra} `).replace(' role="img" aria-label="kiri"', ' aria-hidden="true"')
const word = inline('wordmark.svg', 'word')
// As in the program: the mark is mark.png, or icon.png when there is none.
const png = (...at) => `data:image/png;base64,${base64(ROOT, 'assets', ...at)}`
const sized = (src, size, says = '') => `<img class="mono" width="${size}" height="${size}" alt="${says}" src="${src}">`
const markFile = fs.existsSync(path.join(ROOT, 'assets', 'brand', 'mark.png')) ? 'mark.png' : 'icon.png'
const mono = size => sized(png('brand', markFile), size)
const icon = size => sized(png('brand', 'icon.png'), size)
const STATES = [['idle', 'Nothing going on'], ['working', 'At work: the eyes breathe'], ['hibernating', 'All resting'], ['alert', 'Needs you']]
const states = STATES.map(([name, says]) => `<div>${sized(png('mascot', `${name}.png`), 96, says)}${says}</div>`).join('')
const [, , W, H] = read(ROOT, 'assets', 'brand', 'wordmark.svg').match(/viewBox="([^"]+)"/)[1].split(' ').map(Number)
const wordPath = read(ROOT, 'assets', 'brand', 'wordmark.svg').match(/<path[^>]* d="([^"]+)"/)[1]
const night = T.color.atlantic, tetsu = T.color.tetsu, paper = T.color.washi
const vars = theme => Object.entries(theme).map(([name, { $value }]) => `--${name.replaceAll('_', '-')}:${$value}`).join(';')

const channel = c => ((c /= 255) <= .04045 ? c / 12.92 : ((c + .055) / 1.055) ** 2.4)
const light = hex => [1, 3, 5].map(at => channel(parseInt(hex.slice(at, at + 2), 16))).reduce((sum, c, ix) => sum + c * [.2126, .7152, .0722][ix], 0)
const contrast = (a, b) => { const [x, y] = [light(a), light(b)].sort((m, n) => n - m); return (x + .05) / (y + .05) }

// ---- The name: how high its letters are, measured on the typeface (Wix Madefor Text, 600)
const X = 20.9
const construction = `<svg class="construction" viewBox="-4 -8 ${W + 34} 80" role="img" aria-label="The word kiri between its baseline, its x-height and its top">
  <path class="G" d="M-4 0H${W + 30}M-4 64H${W + 30}"/><path class="cut" d="M-4 ${X}H${W + 30}"/>
  <path class="solid" d="${wordPath}"/>
  <text x="${W + 7}" y="-1.6">top</text><text x="${W + 7}" y="${X - 1.6}">x-height</text><text x="${W + 7}" y="62.4">baseline</text>
</svg>`
const M = 64 - X
const clear = `<svg class="clear" viewBox="${-M - 4} ${-M - 4} ${W + 2 * M + 8} ${64 + 2 * M + 8}" role="img" aria-label="Clear space around the name: its x-height on every side">
  <rect class="zone" x="${-M}" y="${-M}" width="${W + 2 * M}" height="${64 + 2 * M}"/><rect class="edge" x="0" y="0" width="${W}" height="64"/>
  <path class="solid" d="${wordPath}"/>
  ${[[-M, X], [W, X]].map(([x, y]) => `<rect class="unit" x="${x}" y="${y}" width="${M}" height="${M}"/>`).join('')}
</svg>`

// ---- Color
const ATLANTIC_FAMILIES = [
  ['Tetsu', '鉄', 'Deep navy. The chassis the window stands on, the plates on it and the wells one writes in.'],
  ['Urushi', '漆', 'A step lighter, so a card is felt as nearer without a shadow.'],
  ['Hinoki', '桧', 'Hairlines, the light on top of a plate, what is chosen, and the mint of what a change adds.'],
  ['Rice paper', '紙', 'Warm ink instead of white. It fades in steps, and the faintest is never for reading.'],
  ['Pigment', '柿', 'Coral says an AI is at work. Butter waits for you and measures. Rose says that something failed, and nothing else.'],
]
const FAMILIES = [
  ['Tetsu', '鉄', 'Blue iron. The night it all happens in: the work surface, the bars and the wells one writes in.'],
  ['Urushi', '漆', 'Smoked lacquer. A warmer dark than the ground, so a card is felt as nearer without a shadow.'],
  ['Hinoki', '桧', 'Cypress and the moss on it. Hairlines, what is chosen, and lines that a change adds.'],
  ['Rice paper', '紙', 'Warm ink instead of white. It fades in steps, and the faintest is never for reading.'],
  ['Pigment', '柿', 'Burnt persimmon points. Aged brass measures. Rose says that something failed, and nothing else.'],
]
const chip = (theme, name) => {
  const { $value, $description, family } = theme[name], ground = theme.base.$value
  // One that lets through is read on what is under it, the base: its own letters do not count.
  const text = $value.length > 7 || contrast($value, theme.ink.$value) > contrast($value, theme.base.$value) ? 'var(--ink)' : 'var(--base)'
  const reads = (family === 'Rice paper' || family === 'Pigment' || name === 'moss') && !['accent', 'accent_hover', 'on_accent', 'ink_hover'].includes(name)
  return `<button class="chip" data-copy="${$value}" style="background:${$value};color:${text}"><b>${name}</b><span>${$description}</span><code>${$value}${reads ? ` <i>${contrast($value, ground).toFixed(1)}:1</i>` : ''}</code></button>`
}
const families = (theme, told = FAMILIES) => told.map(([name, sign, says]) => {
  const own = Object.keys(theme).filter(key => theme[key].family === name)
  return `<div class="family"><div class="who"><h3>${name} <span lang="ja">${sign}</span></h3><p>${says}</p></div><div class="chips n${own.length}">${own.map(key => chip(theme, key)).join('')}</div></div>`
}).join('')

const SCALE = [['title', 'One place for every AI you work with', 600], ['heading', 'Two chats are waiting for you', 600], ['body', 'Both changed the same file. Look at the two versions before taking one of them back to the project.', 400], ['label', 'Review changes', 500], ['meta', 'claude-3, 4 files, 2 minutes ago', 400], ['code', 'git diff --stat kiri/claude-3', 400]]

const screens = ['start', 'chat'].filter(name => fs.existsSync(path.join(HERE, 'screens', `${name}.png`)))
const CAPTIONS = { start: 'The start screen: the crow over the name, with ribbed glass behind both.', chat: 'A chat at work. The one texture on it is the hairline above the box.' }
const shown = screens.map(name => `<figure><img alt="${CAPTIONS[name]}" src="data:image/png;base64,${base64(HERE, 'screens', `${name}.png`)}"><figcaption>${CAPTIONS[name]}</figcaption></figure>`).join('')

const type = (css, says) => `<b style="font:600 46px Madefor;color:var(--ink);${css}">${says}</b>`
const rule = (good, drawing, says) => `<figure class="rule ${good ? 'do' : 'dont'}"><div class="stage">${drawing}</div><figcaption><b>${good ? 'Do' : "Don't"}</b> ${says}</figcaption></figure>`
const box = inside => `<div class="mockbox">${inside}<span>Ask for anything</span></div>`

const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>kiri brand guidelines</title>
<link rel="icon" type="image/png" href="${png('brand', 'icon.png')}">
<style>
${font(400)}${font(500)}${font(600)}${code}
:root{${vars(night)}}
.tetsu{${vars(tetsu)}}
.washi{${vars(paper)}}
*{box-sizing:border-box;margin:0}
html{background:var(--base);scroll-behavior:smooth;scroll-padding-top:72px}
body{font:400 16px/1.6 Madefor,"Segoe UI",sans-serif;color:var(--ink);background:var(--base);-webkit-font-smoothing:antialiased}
h1,h2,h3{font-weight:600;letter-spacing:-.015em;line-height:1.12;text-wrap:balance}
h2{font-size:clamp(34px,4.6vw,60px);max-width:16ch}
h3{font-size:20px;line-height:1.3}
p{max-width:62ch;color:var(--ink-soft);text-wrap:pretty}
code{font:400 .86em Cascadia,Consolas,monospace}
[lang=ja]{font-family:"Yu Mincho","Hiragino Mincho ProN","Noto Serif JP",serif;font-weight:400}
a{color:inherit}
:focus-visible{outline:2px solid var(--accent);outline-offset:3px}
.word{height:auto;overflow:visible;display:block}.mono{display:block;flex:none}
nav{position:sticky;top:0;z-index:5;background:var(--chrome);border-bottom:1px solid var(--line);display:flex;gap:26px;align-items:center;padding:0 clamp(20px,5vw,72px);height:56px;font-size:14px;color:var(--ink-soft);overflow-x:auto;white-space:nowrap}
nav a{text-decoration:none;padding:6px 0}nav a:hover{color:var(--ink)}nav .home{color:var(--ink);display:flex;margin-right:auto}
section{padding:clamp(72px,11vw,152px) clamp(20px,5vw,72px);background:var(--base);color:var(--ink);border-bottom:1px solid var(--line)}
section>.in{max-width:1240px;margin:auto}
.head{display:grid;grid-template-columns:minmax(0,7fr) minmax(0,5fr);gap:24px 64px;align-items:end;margin-bottom:clamp(40px,6vw,80px)}
/* cover */
.cover{min-height:calc(100svh - 56px);padding-block:clamp(32px,5vw,64px);display:grid}
.cover .in{display:grid;grid-template-columns:minmax(0,5fr) minmax(0,7fr);gap:32px 48px;align-items:center;width:100%}
.cover h1{font-size:clamp(40px,5.4vw,76px);max-width:11ch}

.cover p{margin-top:24px;font-size:18px;max-width:40ch}
.meaning{display:flex;gap:40px;margin-top:clamp(32px,4vw,56px)}
.meaning div{display:grid;grid-template-columns:auto 1fr;gap:0 14px;align-items:center}
.meaning [lang=ja]{font-size:44px;line-height:1}.meaning span{font-size:14px;color:var(--ink-soft);line-height:1.4}
.seal{position:relative;aspect-ratio:1;width:min(100%,620px);margin:auto;display:grid;place-items:center;color:inherit}
.seal canvas{position:absolute;inset:0;width:100%;height:100%}.seal svg{position:relative;width:50%}
/* mark */
.two{display:grid;grid-template-columns:minmax(0,7fr) minmax(0,5fr);gap:20px}
.panel{background:var(--card);border:1px solid var(--line);border-radius:11px;padding:clamp(18px,2.6vw,36px);display:flex;flex-direction:column;gap:18px}
.panel>svg{width:100%;height:auto;margin:auto 0}
.construction .g{stroke:var(--line);stroke-width:.08}.construction .G{stroke:var(--line-strong);stroke-width:.1}
.construction path{fill:none}
.construction .G{stroke:var(--line-strong);stroke-width:.25}.construction .cut{stroke:var(--accent);stroke-width:.3}.construction .solid{fill:var(--ink)}
.construction text{font:3.4px Cascadia,monospace;fill:var(--ink-soft)}
.solid{fill:var(--ink)}.open{fill:var(--ink);fill-opacity:.1;stroke:var(--ink);stroke-width:.22}
.zone{fill:none;stroke:var(--accent);stroke-width:.6;stroke-dasharray:3 2}.edge{fill:none;stroke:var(--line-strong);stroke-width:.2}.unit{fill:var(--accent);fill-opacity:.2;stroke:var(--accent);stroke-width:.2}
.stack{display:grid;gap:20px;grid-template-rows:1fr auto}
.sizes{flex:1;align-content:center;justify-content:space-between;background:var(--base);border-radius:7px;padding:24px 28px;display:flex;align-items:flex-end;gap:26px;flex-wrap:wrap}.sizes div{display:grid;justify-items:center;gap:10px;font-size:12px;color:var(--ink-muted)}.sizes .mono{color:var(--ink)}
.grounds{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:20px;margin-top:20px}
.grounds div{border-radius:11px;padding:52px 20px;display:grid;place-items:center;border:1px solid var(--line)}.grounds .word{width:min(150px,60%)}
/* color */
.family{display:grid;grid-template-columns:minmax(0,3fr) minmax(0,9fr);gap:20px 48px;padding:28px 0;border-top:1px solid var(--line)}
.who h3 span{color:var(--ink-muted);margin-left:4px}.who p{font-size:15px;margin-top:8px}
.chips{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:1px;background:var(--line);border:1px solid var(--line);border-radius:11px;overflow:hidden}
.chips.n5{grid-template-columns:repeat(6,minmax(0,1fr))}.chips.n5>*{grid-column:span 2}.chips.n5>:nth-child(n+4){grid-column:span 3}
.chips.n4{grid-template-columns:repeat(4,minmax(0,1fr))}.chips.n2{grid-template-columns:repeat(2,minmax(0,1fr))}
.chips.n7{grid-template-columns:repeat(12,minmax(0,1fr))}.chips.n7>*{grid-column:span 3}.chips.n7>:nth-child(n+5){grid-column:span 4}
.chip{all:unset;box-sizing:border-box;cursor:pointer;min-height:136px;padding:16px 18px;display:grid;align-content:space-between;gap:14px;position:relative}
.chip:focus-visible{outline:2px solid var(--accent);outline-offset:-3px}
.chip b{font-weight:600}.chip span{font-size:13px;line-height:1.35}.chip i{font-style:normal;float:right}
.share{display:flex;height:112px;border-radius:11px;overflow:hidden;border:1px solid var(--line);margin-top:56px}
.share div{padding:16px 18px;font-size:14px;display:grid;align-content:end}
.note{margin-top:20px;font-size:15px}
/* texture */
.samples{display:grid;grid-template-columns:minmax(0,5fr) minmax(0,7fr);gap:20px}
.samples .panel{min-height:200px;justify-content:space-between}.samples .tall{grid-row:span 2}
.samples .seal{width:100%;max-width:400px}
.pill{display:inline-flex;align-items:center;gap:10px;height:30px;padding:0 14px;border-radius:15px;border:1px solid var(--line);background:var(--card);position:relative;overflow:hidden;font-size:13px;font-weight:500;align-self:flex-start}
.pill canvas{position:absolute;left:0;right:0;bottom:0;width:100%;height:2px}
.meter{height:2px;background:var(--line);width:100%;position:relative}.meter canvas{position:absolute;left:0;top:0;height:2px;width:62%}
.metered{display:grid;gap:12px}.metered div:first-child{display:flex;justify-content:space-between;font-size:14px}.metered span{color:var(--brass)}
.zoom{image-rendering:pixelated;width:100%;height:120px;border-radius:7px}
.steps{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:20px;margin-top:20px}.steps p{font-size:15px;margin-top:6px}
/* type */
.scale>div{display:grid;grid-template-columns:150px minmax(0,1fr);gap:16px 32px;align-items:baseline;padding:22px 0;border-top:1px solid var(--line)}
.scale span{font-size:13px;color:var(--ink-muted)}.scale .say{overflow-wrap:anywhere}
/* motion */
.motion{display:grid;grid-template-columns:minmax(0,5fr) minmax(0,7fr);gap:20px}
.demo{position:relative;margin:auto 0}.demo canvas{position:absolute;left:12px;right:12px;top:-1px;width:calc(100% - 24px);height:2px}
table{border-collapse:collapse;width:100%;font-size:15px}td,th{text-align:left;padding:13px 16px 13px 0;border-top:1px solid var(--line);vertical-align:top;font-weight:400;color:var(--ink-soft)}th{color:var(--ink);font-weight:500;white-space:nowrap}.motion td:nth-child(2){white-space:nowrap;min-width:110px}
.bar{display:block;height:2px;background:var(--brass);margin-top:10px}
.scroll{overflow-x:auto}
/* rules */
.rules{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:32px 20px}
.rule .stage{height:210px;border-radius:11px;border:1px solid var(--line);background:var(--card);display:grid;place-items:center;overflow:hidden;padding:16px}
.rule figcaption{margin-top:12px;font-size:14px;line-height:1.45;color:var(--ink-soft)}.rule b{font-weight:600;color:var(--moss)}.rule.dont b{color:var(--error)}
.rule.dont .stage{border-color:color-mix(in srgb,var(--error) 45%,var(--line))}
.mockbox{width:100%;height:56px;border-radius:11px;border:1px solid var(--line);background:var(--well);display:flex;align-items:center;gap:10px;padding:0 14px;color:var(--ink-muted);font-size:14px}
.screens{display:grid;gap:40px}.screens img{width:100%;display:block;border-radius:11px;border:1px solid var(--line)}.screens figcaption{margin-top:12px;color:var(--ink-soft);font-size:15px}
.swatch{display:inline-block;width:14px;height:14px;border-radius:3px;border:1px solid var(--line-strong);vertical-align:-2px;margin-right:8px}
footer{padding:48px clamp(20px,5vw,72px);background:var(--chrome);color:var(--ink-soft);font-size:14px}footer div{max-width:1240px;margin:auto}
.said{position:fixed;left:50%;bottom:28px;translate:-50% 0;background:var(--ink);color:var(--base);padding:8px 16px;border-radius:7px;font-size:14px;opacity:0;pointer-events:none;transition:opacity .18s}.said.on{opacity:1}
@media(max-width:900px){.head,.cover .in,.two,.family,.samples,.motion{grid-template-columns:minmax(0,1fr)}.cover .seal{width:min(100%,380px);order:-1}.rules{grid-template-columns:repeat(2,minmax(0,1fr))}.steps,.grounds{grid-template-columns:minmax(0,1fr)}.chips[class]{grid-template-columns:repeat(2,minmax(0,1fr))}.chips[class]>*{grid-column:auto!important}.chips[class]>:last-child:nth-child(odd){grid-column:1/-1!important}.scale>div{grid-template-columns:minmax(0,1fr);gap:4px}}
@media(max-width:520px){.rules{grid-template-columns:minmax(0,1fr)}.meaning{flex-direction:column;gap:18px}}
@media(prefers-reduced-motion:reduce){html{scroll-behavior:auto}}
</style></head><body>
<nav><a class="home" href="#cover" aria-label="kiri">${mono(26)}</a><a href="#name">Name</a><a href="#color">Color</a><a href="#texture">Texture</a><a href="#type">Type</a><a href="#motion">Motion</a><a href="#rules">Rules</a><a href="#tokens">Tokens</a></nav>

<section class="cover" id="cover"><div class="in">
  <div><h1>Quiet at night, clear by day.</h1><p>How kiri looks and moves, and how little of it there should be. The program is for reading and deciding; the brand stays out of the way.</p>
    <div class="meaning"><div><span lang="ja">切</span><span>kiri, the cut<br>of a blade</span></div><div><span lang="ja">霧</span><span>kiri, the mist<br>of the night</span></div></div></div>
  <div class="seal"><canvas data-seal width="440" height="440"></canvas>${word}</div>
</div></section>

<section id="name"><div class="in">
  <div class="head"><h2>Four letters, nothing else</h2><p>The name is the logo: kiri, set in Wix Madefor Text at weight 600, always in lowercase, also where a sentence starts. One flat ink on one flat ground.</p></div>
  <div class="two"><div class="panel">${construction}<p>The letters as the typeface draws them, set a hair closer.</p></div>
  <div class="panel">${clear}<p>Clear space: its own x-height on every side. Never lower than 16 pixels.</p></div></div>
  <div class="grounds"><div>${word}</div><div class="washi" style="background:var(--base);color:var(--ink)">${word}</div><div style="background:var(--accent);color:var(--on-accent)">${word}</div></div>
  <div class="two" style="margin-top:20px"><div class="panel"><div class="sizes washi">${[16, 20, 24, 32, 48, 72].map(size => `<div>${icon(size)}${size}</div>`).join('')}<div>${mono(48)}in the window</div></div><h3>The crow</h3><p>It stands for kiri in the taskbar, the notification area and the title bar, in its own colors in every theme and with nothing behind it.</p></div>
  <div class="panel"><h3>To put the mark in its place</h3><p>Change the files in <code>assets/brand/</code>, keeping their names, then run <code>node assets/brand/make.mjs</code> and build.</p><table><tr><th><code>icon.png</code></th><td>The app icon and the mark, square, 256 px or more, with transparency</td></tr><tr><th><code>icon-small.png</code></th><td>Optional: a simpler one, up to 24 pixels</td></tr><tr><th><code>mark.png</code></th><td>Optional: another one inside the program</td></tr><tr><th><code>wordmark.svg</code></th><td>The name on the start screen, in <code>currentColor</code></td></tr><tr><th><code>../mascot/*.png</code></th><td>The crow in each state, all on the same outline</td></tr></table></div></div>
  <div class="panel" style="margin-top:20px"><div class="sizes">${states}</div><h3>One crow, four faces</h3><p>It says how all the chats are doing together, the same in the strip at the bottom and, large, over the name on the start screen. Another state fades in over the old one.</p></div>
</div></section>

<section id="color"><div class="in">
  <div class="head"><h2>Atlantic Night, the one it opens with</h2><p>A deep navy. What is read passes 4.5:1 on the surfaces it sits on, and a test in the program checks it. The ratio shown is against the base. Press a color to copy it.</p></div>
  ${families(night, ATLANTIC_FAMILIES)}
  <div class="share" role="img" aria-label="Share of each color on a screen: 95 percent ground and ink, 5 percent accent"><div style="flex:62;background:var(--base)">Ground, 62%</div><div style="flex:18;background:var(--card)">Cards, 18%</div><div style="flex:15;background:var(--ink);color:var(--base)">Ink, 15%</div><div style="flex:5;background:var(--accent)"></div></div>
  <p class="note">The accent, the brass and all texture together stay under 5% of any screen.</p>
</div></section>
<section class="tetsu"><div class="in">
  <div class="head"><h2>Tetsu, for the night</h2><p>Pigments of Japanese craft rather than grey: the same roles on blue iron, with persimmon and aged brass.</p></div>
  ${families(tetsu)}
</div></section>
<section class="washi"><div class="in">
  <div class="head"><h2>Washi, for the day</h2><p>The same roles on warm paper. The pigments go darker, not brighter, so that they read on it as ink does.</p></div>
  ${families(paper)}
</div></section>

<section id="texture"><div class="in">
  <div class="head"><h2>Smoke with a grain</h2><p>Persimmon burns to brass and cools to cypress. It is computed, never a picture: slow noise for the smoke, an 8 by 8 dither and a fine grain on top. It does not glow. It has a few small places, and no more.</p></div>
  <div class="samples"><div class="panel tall"><div class="seal"><canvas data-seal width="440" height="440"></canvas>${word}</div><div><h3>The seal</h3><p>Behind the name on the start screen in Tetsu and Washi; Atlantic Night has ribbed glass there instead. A third of its strength at most, gone before its edge.</p></div></div>
  <div class="panel"><div class="pill">Working<canvas data-strip width="320" height="4"></canvas></div><div><h3>The working pill</h3><p>Two pixels along the bottom of the one agent that is at work.</p></div></div>
  <div class="panel"><div class="metered"><div>Context used <span>62%</span></div><div class="meter"><canvas data-strip width="640" height="4"></canvas></div></div><div><h3>The meter</h3><p>Two pixels high. Past its warning it turns to solid brass, with no texture.</p></div></div></div>
  <div class="steps"><div><canvas class="zoom" data-stage="0" width="150" height="40"></canvas><h3>1. Gradient</h3><p>Accent, brass, line. Always in that order.</p></div><div><canvas class="zoom" data-stage="1" width="150" height="40"></canvas><h3>2. Smoke</h3><p>Slow noise moves where each color falls.</p></div><div><canvas class="zoom" data-stage="2" width="150" height="40"></canvas><h3>3. Dither and grain</h3><p>So that it looks like pigment on paper, not light.</p></div></div>
</div></section>

<section id="type"><div class="in">
  <div class="head"><h2>Two voices</h2><p>Wix Madefor Text says everything. Cascadia Mono is only for code, paths and commands. Weight and ink carry the hierarchy; size changes little.</p></div>
  <div class="scale">${SCALE.map(([name, says, weight]) => `<div><span>${name}, ${T.type.scale_px[name]} px, ${weight}</span><div class="say" style="font:${weight} ${T.type.scale_px[name]}px/1.35 ${name === 'code' ? 'Cascadia,Consolas,monospace' : 'Madefor,sans-serif'}">${says}</div></div>`).join('')}</div>
</div></section>

<section id="motion"><div class="in">
  <div class="head"><h2>Almost nothing moves</h2><p>The name stands still, everywhere. What moves says that something is happening, and stops when it does. What changes once does so with a short spring, without a bounce.</p></div>
  <div class="motion"><div class="panel"><div class="demo"><canvas data-flow width="640" height="4"></canvas>${box('')}</div><p>The hairline over the chat box, while an agent works.</p></div>
  <div class="panel"><table><tr><th>Settle</th><td>${T.motion.settle_ms} ms</td><td>A screen or a card appearing: one fade, no bounce.</td></tr><tr><th>Working hairline</th><td>${T.motion.hairline_pass_ms} ms</td><td>One pass over the chat box, two pixels high. Solid brass when it waits for you, solid rose if it failed, nothing at rest.</td></tr><tr><th>The crow's eyes</th><td>${T.motion.breath_ms} ms</td><td>While an AI works, their light goes from dim to full and back.</td></tr><tr><th>Reduced motion</th><td>0 ms</td><td>Everything stands still, already in its final place.</td></tr></table><p>No floating lines, nothing inside the box. Of the crow only the light of its eyes moves, and only while an AI works.</p></div></div>
</div></section>
${shown ? `<section id="use"><div class="in"><div class="head"><h2>In the program</h2><p>Real windows of kiri, with made-up AIs in them.</p></div><div class="screens">${shown}</div></div></section>` : ''}
<section id="rules"><div class="in">
  <div class="head"><h2>Do and don't</h2><p>Most mistakes add something. When in doubt, take it out.</p></div>
  <div class="rules">
    ${rule(true, `<div style="width:120px">${word}</div>`, 'use one flat ink, on a flat ground.')}
    ${rule(true, `<div class="seal" style="width:180px"><canvas data-seal width="440" height="440"></canvas>${word}</div>`, 'keep the seal quiet, and only on the start screen.')}
    ${rule(true, box(''), 'leave the chat box empty. It is for words.')}
    ${rule(true, `<button class="btn" tabindex="-1" style="font:600 14px Madefor;background:var(--brass);color:var(--on-accent);border:0;border-radius:7px;padding:10px 18px">Allow once</button>`, 'fill one thing with brass: the one that waits for the person.')}
    ${rule(false, type('', 'KIRI Kiri'), 'write the name with capitals.')}
    ${rule(false, `<div style="width:120px;filter:drop-shadow(0 0 14px #E05D3A) drop-shadow(0 0 5px #D6A14E)">${word}</div>`, 'make it glow.')}
    ${rule(false, box(mono(20)), 'put a mark inside the chat box, nor on its edge.')}
    ${rule(false, `<div style="width:120px;transform:rotate(-14deg) scaleX(1.35)">${word}</div>`, 'turn it or stretch it.')}
    ${rule(false, type('background:linear-gradient(90deg,#E05D3A,#D6A14E);-webkit-background-clip:text;color:transparent', 'kiri'), 'fill the letters with a gradient.')}
    ${rule(false, type('letter-spacing:.32em', 'kiri'), 'space the letters out.')}
    ${rule(false, `<canvas data-strip width="400" height="200" style="width:calc(100% + 32px);height:210px;margin:-16px"></canvas>`, 'cover a surface with the texture. It is a detail.')}
    ${rule(false, `<div style="display:flex;gap:10px">${['accent', 'brass', 'moss', 'error'].map(one => `<i style="width:44px;height:30px;border-radius:7px;background:var(--${one})"></i>`).join('')}</div>`, 'fill four things with color at once. If everything points, nothing does.')}
  </div>
</div></section>

<section id="tokens"><div class="in">
  <div class="head"><h2>One to one with the code</h2><p>Each name is a field of <code>Tintes</code> in <code>src/tema.rs</code>, in <code>ATLANTIC</code>, <code>TETSU</code> and <code>WASHI</code>. <code>docs/brand/TOKENS.json</code> has the same ones, and a test fails if they ever differ.</p></div>
  <div class="scroll"><table>${Object.keys(night).map(name => `<tr><th><code>${name}</code></th><td><span class="swatch" style="background:${night[name].$value}"></span><code>${night[name].$value}</code></td><td><span class="swatch" style="background:${tetsu[name].$value}"></span><code>${tetsu[name].$value}</code></td><td><span class="swatch" style="background:${paper[name].$value}"></span><code>${paper[name].$value}</code></td><td>${night[name].family}</td><td>${night[name].$description}</td></tr>`).join('')}</table></div>
</div></section>
<footer><div>kiri is made by Ander Simón. The code is Apache-2.0; the name is not. Made from <code>docs/brand/TOKENS.json</code> and <code>assets/brand/</code> with <code>node docs/brand/make.mjs</code>.</div></footer>
<div class="said" role="status"></div>
<script>
const STOPS=${JSON.stringify(T.texture.stops)}.map(h=>[1,3,5].map(a=>parseInt(h.slice(a,a+2),16)));
const BAYER=(n=>{let m=[[0]];while(m.length<n){const s=m.length;m=Array.from({length:s*2},(_,y)=>Array.from({length:s*2},(_,x)=>4*m[y%s][x%s]+[[0,2],[3,1]][y<s?0:1][x<s?0:1]))}return m.map(r=>r.map(v=>(v+.5)/(n*n)-.5))})(8);
const hash=(x,y)=>{let h=Math.imul(x,374761393)+Math.imul(y,668265263)|0;h=Math.imul(h^h>>>13,1274126177);return((h^h>>>16)>>>0)/4294967295};
const ease=v=>v*v*(3-2*v);
const noise=(x,y)=>{const a=Math.floor(x),b=Math.floor(y),u=ease(x-a),v=ease(y-b),m=(p,q,t)=>p+(q-p)*t;return m(m(hash(a,b),hash(a+1,b),u),m(hash(a,b+1),hash(a+1,b+1),u),v)};
const smoke=(x,y)=>noise(x,y)*.55+noise(x*2.1+7,y*2.1+3)*.3+noise(x*4.3+1,y*4.3+9)*.15;
const color=t=>{t=Math.min(Math.max(t,0),1)*2;const i=Math.min(Math.floor(t),1),f=t-i;return STOPS[i].map((c,k)=>c+(STOPS[i+1][k]-c)*f)};
function paint(canvas,at){const{width:w,height:h}=canvas,c=canvas.getContext('2d'),d=c.createImageData(w,h);for(let y=0;y<h;y++)for(let x=0;x<w;x++){const[t,a,g]=at(x/w,y/h,x,y),rgb=color(t+(g?BAYER[y%8][x%8]*.16:0)),n=g?(hash(x+91,y+17)-.5)*255*${T.texture.grain}*2:0,o=(y*w+x)*4;d.data[o]=rgb[0]+n;d.data[o+1]=rgb[1]+n;d.data[o+2]=rgb[2]+n;d.data[o+3]=255*Math.min(Math.max(a+(g?BAYER[y%8][x%8]*.1*Math.min(a*8,1):0),0),1)}c.putImageData(d,0,0)}
document.querySelectorAll('[data-seal]').forEach(c=>paint(c,(u,v)=>{const x=u-.5,y=v-.5,s=smoke(u*3.2,v*3.2),r=Math.hypot(x,y)*2;const f=ease(Math.min(Math.max((1-r-(s-.5)*.7)*1.35,0),1))*ease(Math.min(Math.max((1-r)*5,0),1));return[r*.95+(s-.5)*.9,f*.34,1]}));
document.querySelectorAll('[data-strip]').forEach(c=>paint(c,(u,v)=>[u+(smoke(u*6,v*2)-.5)*.3,1,1]));
document.querySelectorAll('[data-stage]').forEach(c=>{const s=+c.dataset.stage;paint(c,(u,v)=>[u+(s?(smoke(u*5,v*2)-.5)*.6:0),1,s>1])});
const still=matchMedia('(prefers-reduced-motion:reduce)').matches;
document.querySelectorAll('[data-flow]').forEach(c=>{const draw=o=>paint(c,(u,v)=>{const w=(u+o)%1;return[(w<.5?w:1-w)*2+(smoke(u*6,v*2)-.5)*.3,1,1]});draw(0);if(still)return;let seen=false,last=0;new IntersectionObserver(([e])=>{seen=e.isIntersecting;if(seen)requestAnimationFrame(go)}).observe(c);function go(now){if(!seen)return;if(now-last>66){last=now;draw(1-now/${T.motion.hairline_pass_ms}%1)}requestAnimationFrame(go)}});
const said=document.querySelector('.said');let hide;document.querySelectorAll('[data-copy]').forEach(b=>b.addEventListener('click',()=>{navigator.clipboard?.writeText(b.dataset.copy);said.textContent=b.dataset.copy+' copied';said.classList.add('on');clearTimeout(hide);hide=setTimeout(()=>said.classList.remove('on'),1400)}));
</script></body></html>
`
fs.writeFileSync(path.join(HERE, 'kiri-brand-guidelines.html'), html)
console.log(`kiri-brand-guidelines.html, ${(html.length / 1024).toFixed(0)} KB, ${screens.length} screens`)
