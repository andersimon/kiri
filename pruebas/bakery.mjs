// The made-up bakery of the README photos, in English: a throwaway project with git, and what is said in its chats.
//
//   node pruebas/bakery.mjs <an empty folder>/bakery
//
// A script asks for it with memoria {"english":true}. It is Spanish without that, as the other scripts expect.
import { execFileSync } from 'node:child_process'
import { mkdirSync, readdirSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const TITLES = ['The autumn menu', 'Summer opening hours', 'Photos for the website', 'Orders by WhatsApp', 'The rye loaf',
  'Allergen labels', 'The flour invoice', 'A sign for the bank holiday']
export const QUESTIONS = [
  'Look at the menu and tell me what is missing for autumn. Do not change anything yet.',
  'What if we drop the sandwich loaf? Hardly anyone has asked for it since September.',
  'Fine. Write it with the same words we use in the shop, nothing fancy.',
  'Compare the hours on the website with the ones on the door. I do not think they match.',
]
export const ANSWERS = [
  'I looked at the menu and at the last six weeks of sales. There are three things I would do before October:\n\n1. **Move the pumpkin bread** to the first line. It is what people order most.\n2. Take the ice cream off the second page. It has been there since July.\n3. Add the price of the one-kilo loaf, which is only said out loud now.\n\nThe rest is fine as it is.',
  'The sandwich loaf sells two a day, almost always to the same people. I would keep it **to order only**: it takes no oven space in the morning and nobody goes without.\n\nOne line on the menu is enough: `Sandwich loaf: order it the day before`.',
  'Done. I changed four sentences and left the prices alone. My only doubt is "three-day sourdough": in the shop you just say "three-day", so I left it like that.',
  'They do not match. On the website, Saturday closes at **14:00**, and the door says **14:30**. The Monday of the fair is missing too. Which one is right?',
]
export const STEPS = [
  ['Read', { file_path: 'menu.md' }, '# Menu\n\nCountry loaf\nRye loaf\nOne-kilo loaf'],
  ['Bash', { command: 'git log --oneline -5' }, '3f1c2ab September prices\n91b0d77 The one-kilo loaf'],
  ['Grep', { pattern: 'hours', path: '.' }, 'web/index.html:42\ndoor.txt:1'],
  ['Edit', { file_path: 'menu.md', old_string: 'Fig ice cream', new_string: 'Pumpkin bread' }, 'Done'],
]
export const THOUGHT = 'First the menu, then the sales.'

/** What the fake AI says and does when it works in this project. */
export const WORK = {
  phrase: 'I looked at the menu and at these weeks of sales. The pumpkin bread is what people order most, so I would move it to the first line. '
    + 'The ice cream has been on the second page since July and is no longer made. The rest is fine as it is, and I left the prices alone. ',
  steps: [['Read menu.md', 'read', { file_path: 'menu.md' }], ['git log --oneline -5', 'execute', { command: 'git log --oneline -5' }],
    ['Search "hours"', 'search', { pattern: 'hours' }]],
  done: 'Done',
  changes: {
    opencode: {
      'menu.md': text => text.replace('- Fig ice cream, €2.50', '- Pumpkin pie, €2.80\n- Apple fritters, €1.60'),
      'web/index.html': text => text.replace('every morning.', 'every morning. The autumn menu is here.'),
      'web/autumn.html': () => '<!doctype html>\n<html lang="en">\n<h1>The autumn menu</h1>\n<p>Pumpkin pie and apple fritters.</p>\n</html>\n',
    },
    copilot: {
      'menu.md': text => text.replace('- Fig ice cream, €2.50\n', '').replace('- Country loaf, €2.40', '- Pumpkin bread, €3.20\n- Country loaf, €2.40'),
      'web/style.css': text => text.replace('color: #3b2a1a;', 'color: #3b2a1a;\n  background: #f6ead8;').replace('14px', '16px'),
    },
    gemini: { 'hours.txt': text => text.replace('14:30', '14:00') },
  },
}

const FILES = {
  'menu.md': '# Menu\n\n- Country loaf, €2.40\n- Rye loaf, €2.90\n- One-kilo loaf, €4.20\n- Fig ice cream, €2.50\n',
  'hours.txt': 'Monday to Friday, 7:00 to 20:00\nSaturday, 8:00 to 14:30\n',
  'web/index.html': '<!doctype html>\n<html lang="en">\n<link rel="stylesheet" href="style.css">\n<h1>Bakery</h1>\n<p>Fresh bread every morning.</p>\n</html>\n',
  'web/style.css': 'body {\n  color: #3b2a1a;\n  font-size: 14px;\n}\n',
  'src/prices.ts': 'export const prices: Record<string, number> = {\n  country: 2.4,\n  rye: 2.9,\n  kilo: 4.2,\n}\n\nexport const priceOf = (bread: string, pieces: number) => (prices[bread] ?? 0) * pieces\n',
  'src/oven.rs': `//! The oven: temperatures and batches.

use std::time::Duration;

const HOTTEST: u16 = 280;

/// What goes in the oven at once.
#[derive(Debug, Clone)]
pub struct Batch {
    pub bread: String,
    pub pieces: u32,
    pub heat: u16,
    pub time: Duration,
}

impl Batch {
    pub fn new(bread: &str, pieces: u32) -> Self {
        Self {
            bread: bread.to_string(),
            pieces,
            heat: 230,
            time: Duration::from_secs(35 * 60),
        }
    }

    /// Turns the oven up, no further than it can take.
    pub fn warm(&mut self, degrees: u16) {
        self.heat = (self.heat + degrees).min(HOTTEST);
    }

    pub fn fits(&self, trays: u32) -> bool {
        self.pieces <= trays * 12
    }
}

pub fn bake(batches: &[Batch]) -> Duration {
    let mut total = Duration::ZERO;
    for batch in batches {
        if batch.pieces == 0 {
            continue;
        }
        println!("Baking {} at {} degrees", batch.bread, batch.heat);
        total += batch.time;
    }
    total
}

pub fn price_of(batch: &Batch, price: f64) -> f64 {
    let whole = price * f64::from(batch.pieces);
    (whole * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oven_does_not_burn() {
        let mut batch = Batch::new("rye", 24);
        batch.warm(90);
        assert_eq!(batch.heat, HOTTEST);
        assert!(batch.fits(2));
    }
}
`,
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const folder = resolve(process.argv[2])
  mkdirSync(folder, { recursive: true })
  if (readdirSync(folder).length) throw new Error(`${folder} is not empty`)
  for (const [name, text] of Object.entries(FILES)) {
    mkdirSync(dirname(join(folder, name)), { recursive: true })
    writeFileSync(join(folder, name), text)
  }
  const git = (...order) => execFileSync('git', ['-c', 'user.name=Bakery', '-c', 'user.email=bakery@example.com', '-c', 'core.autocrlf=false', ...order], { cwd: folder, stdio: 'ignore' })
  git('init', '-b', 'main'); git('add', '.'); git('commit', '-m', 'September prices')
}
