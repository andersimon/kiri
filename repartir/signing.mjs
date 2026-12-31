// What signs a release of kiri, and where its key is. The private half is kept in the Windows Credential Manager of the
// owner's computer and nowhere else; the public half is in src/updates/public.key, which goes inside kiri. A release is
// signed as src/updates/signed.rs checks it: ECDSA P-256 with SHA-256, the two numbers one after the other, in base64,
// over `kiri-update-v1\n<version>\n<sha256 of kiri.zip>\n<its size>\n<sha256 of the notes>\n`.
import { spawnSync } from 'node:child_process'
import { createHash, createPrivateKey, createPublicKey, sign, verify } from 'node:crypto'
import { readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = dirname(dirname(fileURLToPath(import.meta.url)))
// The two variables are for trying these scripts out, with a key that is not the real one.
export const CREDENTIAL = process.env.KIRI_KEY_CREDENTIAL ?? 'kiri-update-signing-key'
export const PUBLIC_FILE = process.env.KIRI_KEY_PUBLIC ?? join(ROOT, 'src', 'updates', 'public.key')

// By its full path: one of that name in the folder a script runs in is not run.
export const POWERSHELL = join(process.env.SystemRoot ?? '', 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe')

const hashOf = data => createHash('sha256').update(data).digest('hex')

export const manifest = (version, sha256, size, notes) =>
  Buffer.from(`kiri-update-v1\n${version}\n${sha256}\n${size}\n${hashOf(notes)}\n`)

/** What the card shows as new: the first four lines of that text, plain, with no addresses and 90 letters at most each. */
export function plain(text) {
  return text.split(/\r?\n/)
    .map(line => line.trim()
      .replace(/^\d{4}-\d{2}-\d{2}\.\s*/, '')
      .replace(/^#+\s*/, '')
      .replace(/^[-*+]\s+/, '• ')
      .replace(/!\[[^\]]*\]\([^)]*\)/g, '')
      .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
      .replace(/https?:\/\/\S+|<[^>]*>|[*`]|\p{C}/gu, '')
      .replace(/\s+/g, ' ')
      .trim())
    .filter(line => /[\p{L}\p{N}]/u.test(line))
    .slice(0, 4)
    .map(line => [...line].length > 90 ? `${[...line].slice(0, 90).join('').trimEnd()}…` : line)
    .join('\n')
}

/** The notes of a version, from its section of CHANGELOG.md, or null if kiri's part of it has none. */
export function notesOf(changelog, version) {
  // What follows the next first-level heading is Lup's history, with numbers of its own.
  const ours = changelog.replace(/\r\n/g, '\n').split('\n# ')[0]
  const heading = ours.match(new RegExp(`^## ${version.replaceAll('.', '\\.')}(?![\\w.-]).*$`, 'm'))
  if (!heading) return null
  return plain(ours.slice(heading.index + heading[0].length).split(/^## /m)[0]) || null
}

/** The public half of a key, as public.key writes it. */
export function publicHex(key) {
  const { x, y } = createPublicKey(key).export({ format: 'jwk' })
  return Buffer.concat([Buffer.from(x, 'base64url'), Buffer.from(y, 'base64url')]).toString('hex')
}

function publicKey(hex) {
  const [x, y] = [hex.slice(0, 64), hex.slice(64)].map(half => Buffer.from(half, 'hex').toString('base64url'))
  return createPublicKey({ key: { kty: 'EC', crv: 'P-256', x, y }, format: 'jwk' })
}

/** What `update.json` says of that zip. */
export function signs(key, zip, version, notes) {
  const sha256 = hashOf(zip)
  const signature = sign('sha256', manifest(version, sha256, zip.length, notes), { key, dsaEncoding: 'ieee-p1363' })
  return { version, sha256, size: zip.length, notes, signature: signature.toString('base64') }
}

export function checks(hex, update, zip) {
  const sha256 = hashOf(zip)
  const signature = Buffer.from(update.signature, 'base64')
  const signed = manifest(update.version, update.sha256, update.size, update.notes)
  return update.sha256 === sha256 && update.size === zip.length
    && verify('sha256', signed, { key: publicKey(hex), dsaEncoding: 'ieee-p1363' }, signature)
}

/** The public key kiri carries, or null while there is only the placeholder. */
export function embedded() {
  const line = readFileSync(PUBLIC_FILE, 'utf8').split(/\r?\n/).map(line => line.trim())
    .find(line => line && !line.startsWith('#'))
  return /^[0-9a-f]{128}$/i.test(line ?? '') ? line.toLowerCase() : null
}

export function writesPublic(hex) {
  writeFileSync(PUBLIC_FILE, `# The public half of the key that signs kiri's releases. \`node repartir/key.mjs\` writes it.\n${hex}\n`)
}

// The Credential Manager, through PowerShell. The secret goes in by stdin and comes out by a pipe only this program reads:
// never in arguments, never on the screen, never in a file.
const CREDENTIALS = `
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Kept {
  [StructLayout(LayoutKind.Sequential)]
  public struct CREDENTIAL {
    public uint Flags; public uint Type; public IntPtr TargetName; public IntPtr Comment;
    public uint Written; public uint WrittenHigh; public uint Size; public IntPtr Blob; public uint Persist;
    public uint AttributeCount; public IntPtr Attributes; public IntPtr TargetAlias; public IntPtr UserName;
  }
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CredWriteW(ref CREDENTIAL credential, uint flags);
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CredReadW(string target, uint type, uint flags, out IntPtr credential);
  [DllImport("advapi32.dll")] static extern void CredFree(IntPtr buffer);
  public static int Write(string target, byte[] secret) {
    var credential = new CREDENTIAL();
    credential.Type = 1;
    credential.Persist = 2;
    credential.TargetName = Marshal.StringToHGlobalUni(target);
    credential.UserName = Marshal.StringToHGlobalUni("kiri");
    credential.Size = (uint)secret.Length;
    credential.Blob = Marshal.AllocHGlobal(secret.Length);
    Marshal.Copy(secret, 0, credential.Blob, secret.Length);
    return CredWriteW(ref credential, 0) ? 0 : Marshal.GetLastWin32Error();
  }
  public static int Read(string target, out byte[] secret) {
    secret = null;
    IntPtr found;
    if (!CredReadW(target, 1, 0, out found)) return Marshal.GetLastWin32Error();
    var credential = (CREDENTIAL)Marshal.PtrToStructure(found, typeof(CREDENTIAL));
    secret = new byte[credential.Size];
    Marshal.Copy(credential.Blob, secret, 0, secret.Length);
    CredFree(found);
    return 0;
  }
}
'@
`

function powershell(body, input = '') {
  const script = Buffer.from(CREDENTIALS + body, 'utf16le').toString('base64')
  return spawnSync(POWERSHELL, ['-NoProfile', '-NonInteractive', '-EncodedCommand', script], { input, encoding: 'utf8' })
}

// A name from a variable of the environment does not get into the script.
const target = () => {
  if (!/^[\w.-]+$/.test(CREDENTIAL)) throw new Error(`Not a name for a credential: ${CREDENTIAL}`)
  return CREDENTIAL
}

/** The private key, or null if this computer holds none. */
export function readsKey() {
  const done = powershell(`
$secret = $null
$code = [Kept]::Read('${target()}', [ref]$secret)
if ($code -eq 1168) { exit 3 }
if ($code -ne 0) { exit 1 }
[Console]::Out.Write([Text.Encoding]::ASCII.GetString($secret))
`)
  if (done.status === 3) return null
  if (done.status !== 0) throw new Error('The Windows Credential Manager did not let the key be read.')
  return createPrivateKey({ key: Buffer.from(done.stdout.trim(), 'base64'), format: 'der', type: 'pkcs8' })
}

export function keepsKey(key) {
  const secret = key.export({ format: 'der', type: 'pkcs8' }).toString('base64')
  const done = powershell(`
$secret = [Text.Encoding]::ASCII.GetBytes([Console]::In.ReadToEnd().Trim())
if ([Kept]::Write('${target()}', $secret) -ne 0) { exit 1 }
`, secret)
  if (done.status !== 0) throw new Error('The Windows Credential Manager did not take the key.')
}
