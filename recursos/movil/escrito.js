// Lo que escribe la IA, con su formato. Se hace con piezas de la página y nunca con texto que el navegador interprete: lo que
// diga una IA, o un archivo que ella haya leído, no puede colar nada aquí.

export function crea(que, clase, ...dentro) {
  const una = document.createElement(que);
  if (clase) una.className = clase;
  una.append(...dentro.filter((d) => d !== null && d !== undefined && d !== false));
  return una;
}

const DENTRO = /(`+)([\s\S]+?)\1|\*\*([^\s*](?:[\s\S]*?[^\s])?)\*\*|(?<![\w*])\*([^\s*](?:[^*]*?[^\s*])?)\*(?!\w)|(?<!\w)_([^\s_](?:[^_]*?[^\s_])?)_(?!\w)|~~(\S(?:[\s\S]*?\S)?)~~|!?\[([^\]]*)\]\(<?([^\s)>]+)>?(?:\s+"[^"]*")?\)|(https?:\/\/[^\s<>()"'`]+[^\s<>()"'`.,;:!?])/;

/** Las letras de una línea: negrita, código, enlaces. */
export function en_linea(texto) {
  const sale = [];
  let queda = texto;
  while (queda) {
    const hallado = DENTRO.exec(queda);
    if (!hallado) break;
    if (hallado.index) sale.push(queda.slice(0, hallado.index));
    const [todo, , codigo, fuerte, cursiva, otra_cursiva, tachado, nombre, donde, suelto] = hallado;
    if (codigo !== undefined) sale.push(crea('code', '', codigo.replace(/^ (.*) $/, '$1')));
    else if (fuerte !== undefined) sale.push(crea('strong', '', ...en_linea(fuerte)));
    else if (cursiva ?? otra_cursiva) sale.push(crea('em', '', ...en_linea(cursiva ?? otra_cursiva)));
    else if (tachado !== undefined) sale.push(crea('s', '', ...en_linea(tachado)));
    else sale.push(enlace(nombre || donde || suelto, donde ?? suelto, todo));
    queda = queda.slice(hallado.index + todo.length);
  }
  if (queda) sale.push(queda);
  return sale;
}

/** Solo a páginas. Un archivo del ordenador no se puede abrir desde aquí: se queda como texto. */
function enlace(nombre, donde, todo) {
  if (!/^https?:\/\//i.test(donde)) return nombre && nombre !== donde ? crea('span', '', ...en_linea(nombre)) : todo;
  const una = crea('a', '', nombre);
  una.href = donde;
  una.target = '_blank';
  una.rel = 'noopener noreferrer';
  return una;
}

const RAYA = /^ {0,3}([-*_])( *\1){2,} *$/;
const TITULO = /^ {0,3}(#{1,6})\s+(.*?)\s*#*$/;
const CERCA = /^( *)(`{3,}|~{3,})\s*([^`]*)$/;
const PUNTO = /^( *)([-*+]|\d{1,9}[.)])\s+(.*)$/;
const CITA = /^ {0,3}> ?(.*)$/;
const SEPARA = /^ *\|?( *:?-+:? *\|)+( *:?-+:? *)?\|? *$/;

const celdas = (linea) => linea.trim().replace(/^\||\|$/g, '').split(/(?<!\\)\|/).map((celda) => celda.trim().replaceAll('\\|', '|'));

/** Todo el texto, en bloques. */
export function escrito(texto) {
  const caja = crea('div', 'escrito');
  caja.append(...bloques(texto.replaceAll('\r\n', '\n').split('\n'), 0));
  return caja;
}

function bloques(lineas, hondo) {
  const sale = [];
  let i = 0;
  while (i < lineas.length) {
    const linea = lineas[i];
    if (!linea.trim()) {
      i += 1;
      continue;
    }
    const cerca = CERCA.exec(linea);
    if (cerca) {
      const dentro = [];
      for (i += 1; i < lineas.length && !(lineas[i].trim().startsWith(cerca[2]) && !lineas[i].trim().slice(cerca[2].length).trim()); i += 1) {
        dentro.push(lineas[i].startsWith(cerca[1]) ? lineas[i].slice(cerca[1].length) : lineas[i]);
      }
      i += 1;
      sale.push(crea('pre', 'codigo', crea('code', '', dentro.join('\n'))));
      continue;
    }
    const titulo = TITULO.exec(linea);
    if (titulo) {
      sale.push(crea(`h${Math.min(titulo[1].length, 4)}`, '', ...en_linea(titulo[2])));
      i += 1;
      continue;
    }
    if (RAYA.test(linea)) {
      sale.push(crea('hr'));
      i += 1;
      continue;
    }
    if (CITA.test(linea) && hondo < 8) {
      const dentro = [];
      for (; i < lineas.length && CITA.test(lineas[i]); i += 1) dentro.push(CITA.exec(lineas[i])[1]);
      sale.push(crea('blockquote', '', ...bloques(dentro, hondo + 1)));
      continue;
    }
    if (PUNTO.test(linea) && hondo < 8) {
      const [lista, sigue] = una_lista(lineas, i, hondo);
      sale.push(lista);
      i = sigue;
      continue;
    }
    if (linea.includes('|') && SEPARA.test(lineas[i + 1] ?? '')) {
      const cabeza = crea('tr', '', ...celdas(linea).map((celda) => crea('th', '', ...en_linea(celda))));
      const filas = [];
      for (i += 2; i < lineas.length && lineas[i].includes('|') && lineas[i].trim(); i += 1) {
        filas.push(crea('tr', '', ...celdas(lineas[i]).map((celda) => crea('td', '', ...en_linea(celda)))));
      }
      sale.push(crea('div', 'tabla', crea('table', '', crea('thead', '', cabeza), crea('tbody', '', ...filas))));
      continue;
    }
    const parrafo = [];
    for (; i < lineas.length && lineas[i].trim() && !(parrafo.length && empieza_otra_cosa(lineas[i])); i += 1) parrafo.push(lineas[i].trim());
    sale.push(crea('p', '', ...por_lineas(parrafo.join('\n'))));
  }
  return sale;
}

/** Las negritas pueden ir de una línea a la siguiente: se miran juntas y luego se parten. */
function por_lineas(texto) {
  return en_linea(texto).flatMap((una) => (typeof una === 'string' ? una.split('\n').flatMap((linea, n) => (n ? [crea('br'), linea] : [linea])) : [una]));
}

const empieza_otra_cosa = (linea) => [CERCA, TITULO, RAYA, CITA, PUNTO].some((cual) => cual.test(linea));

function una_lista(lineas, desde, hondo) {
  const [, margen, marca] = PUNTO.exec(lineas[desde]);
  const con_numeros = /\d/.test(marca);
  const lista = crea(con_numeros ? 'ol' : 'ul');
  if (con_numeros) lista.start = parseInt(marca, 10);
  let i = desde;
  while (i < lineas.length) {
    const punto = PUNTO.exec(lineas[i]);
    if (!punto || punto[1].length < margen.length || punto[1].length > margen.length + 1 || /\d/.test(punto[2]) !== con_numeros) break;
    const suyo = punto[1].length + punto[2].length + 1;
    const dentro = [punto[3]];
    for (i += 1; i < lineas.length; i += 1) {
      const linea = lineas[i];
      const sangria = linea.length - linea.trimStart().length;
      if (!linea.trim()) {
        const otra = lineas[i + 1] ?? '';
        if (!otra.trim() || otra.length - otra.trimStart().length < Math.min(suyo, 2)) break;
        dentro.push('');
      } else if (sangria > margen.length) dentro.push(linea.slice(Math.min(sangria, suyo)));
      else break;
    }
    const cosas = bloques(dentro, hondo + 1);
    // Un punto de una sola línea no lleva párrafo: así va junto.
    lista.append(crea('li', '', ...(cosas[0]?.tagName === 'P' ? [...cosas[0].childNodes, ...cosas.slice(1)] : cosas)));
    while (i < lineas.length && !lineas[i].trim() && PUNTO.test(lineas[i + 1] ?? '')) i += 1;
  }
  return [lista, i];
}
