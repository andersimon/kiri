// El otro lado de `src/enlace/apreton.rs` y `src/enlace/cifrado.rs`: tienen que hacer exactamente lo mismo.
// El cifrado del navegador no funciona sin candado (https), así que va con las bibliotecas de Paul Miller, sin tocar.
import { gcm } from './noble-ciphers/aes.js';
import { hkdf } from './noble-hashes/hkdf.js';
import { sha256 } from './noble-hashes/sha2.js';

export const VERSION = 1;
const de_letras = new TextDecoder('utf-8', { fatal: true });
const a_letras = new TextEncoder();

export function azar(cuantos = 32) {
  return crypto.getRandomValues(new Uint8Array(cuantos));
}

export function en_letras(datos) {
  return btoa(String.fromCharCode(...datos)).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '');
}

/** Nada, si no son 32 bytes bien escritos. */
export function clave_de(texto) {
  if (!/^[A-Za-z0-9_-]{43}$/.test(texto ?? '')) return null;
  const datos = atob(texto.replaceAll('-', '+').replaceAll('_', '/'));
  return Uint8Array.from(datos, (letra) => letra.charCodeAt(0));
}

/** Una clave en una sola dirección. La cuenta no viaja: si un mensaje falta, sobra o se repite, el siguiente no se abre. */
export class Cerradura {
  #clave;
  #van = 0;

  constructor(clave) {
    this.#clave = clave;
  }

  #cuenta() {
    const cuenta = new Uint8Array(12);
    const vista = new DataView(cuenta.buffer);
    vista.setUint32(4, Math.floor(this.#van / 2 ** 32));
    vista.setUint32(8, this.#van >>> 0);
    this.#van += 1;
    return cuenta;
  }

  cierra(texto) {
    return gcm(this.#clave, this.#cuenta()).encrypt(a_letras.encode(texto));
  }

  /** Se rompe si no lo cerró quien tiene la otra llave. */
  abre(cerrado) {
    return de_letras.decode(gcm(this.#clave, this.#cuenta()).decrypt(cerrado));
  }
}

export function una_clave(secreto, del_movil, de_kiri, movil, hacia) {
  const sal = new Uint8Array(64);
  sal.set(del_movil);
  sal.set(de_kiri, 32);
  const para = a_letras.encode(`kiri en el móvil ${VERSION} · ${movil ?? 'nuevo'} · ${hacia}`);
  return hkdf(sha256, secreto, sal, para, 32);
}

/** Las dos llaves de una conexión. */
export function claves(secreto, del_movil, de_kiri, movil) {
  return {
    manda: new Cerradura(una_clave(secreto, del_movil, de_kiri, movil, 'hacia kiri')),
    recibe: new Cerradura(una_clave(secreto, del_movil, de_kiri, movil, 'hacia el móvil')),
  };
}
