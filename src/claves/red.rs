//! Una petición por internet, con lo que ya trae Windows (WinHTTP): sin una librería más para esto.
//!
//! No sigue a donde le manden (una clave solo va a quien se la ha pedido), no guarda galletas y tiene tope de tiempo y
//! de tamaño. Tarda: nunca en el hilo de la ventana.

use std::ffi::c_void;
use std::io::Write;
use std::time::{Duration, Instant};

use rust_i18n::t;

use windows_sys::Win32::Foundation::{GetLastError, SetLastError};
use windows_sys::Win32::Networking::WinHttp::*;

use super::direccion::Direccion;

/// Lo que se espera a que alguien coja el teléfono.
const A_QUE_CONTESTE: i32 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallo {
    /// No hay internet, o ese servidor no existe o no está.
    NoLlega,
    Tarda,
    /// Dice ser quien no es: a ese no se le manda una clave.
    NoSeFia,
    /// No se acaba nunca.
    Enorme,
    /// What came could not be written down.
    NoCabe,
}

impl Fallo {
    /// `quien` es a quien se llamaba.
    pub fn dicho(self, quien: &str) -> String {
        match self {
            Self::NoLlega => t!("network.unreachable", who = quien),
            Self::Tarda => t!("network.slow", who = quien),
            Self::NoSeFia => t!("network.untrusted", who = quien),
            Self::Enorme => t!("network.endless", who = quien),
            Self::NoCabe => t!("network.not_written"),
        }
        .into_owned()
    }
}

pub struct Peticion {
    pub a: Direccion,
    /// Lo que lleva dentro una clave se queda aquí, y esto no se deja imprimir.
    pub cabeceras: Vec<(&'static str, String)>,
    /// Con algo que mandar es una petición de las que se escriben, y va en JSON.
    pub cuerpo: Option<String>,
    pub paciencia: Duration,
    /// Lo más que se le deja contestar, en bytes.
    pub tope: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Respuesta {
    pub estado: u16,
    pub cuerpo: Vec<u8>,
}

impl Respuesta {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.cuerpo).unwrap_or_default()
    }
}

/// Algo que WinHTTP ha abierto y hay que cerrar.
struct Asa(*mut c_void);

impl Asa {
    fn nueva(abierta: *mut c_void) -> Result<Self, Fallo> {
        if abierta.is_null() { Err(que_ha_pasado()) } else { Ok(Self(abierta)) }
    }

    fn pon(&self, opcion: u32, valor: u32) {
        // SAFETY: el asa sigue abierta y las opciones que se ponen aquí son todas un número de cuatro bytes. Si alguna no
        // la conoce este Windows, se queda como viene.
        unsafe { WinHttpSetOption(self.0, opcion, (&raw const valor).cast(), size_of::<u32>() as u32) };
    }
}

impl Drop for Asa {
    fn drop(&mut self) {
        // SAFETY: es suya, y solo se cierra aquí.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn que_ha_pasado() -> Fallo {
    // SAFETY: solo pregunta por el último fallo de este hilo.
    match unsafe { GetLastError() } {
        ERROR_WINHTTP_TIMEOUT => Fallo::Tarda,
        ERROR_WINHTTP_SECURE_FAILURE
        | ERROR_WINHTTP_SECURE_CERT_CN_INVALID
        | ERROR_WINHTTP_SECURE_CERT_DATE_INVALID
        | ERROR_WINHTTP_SECURE_CERT_REVOKED
        | ERROR_WINHTTP_SECURE_CERT_WRONG_USAGE => Fallo::NoSeFia,
        _ => Fallo::NoLlega,
    }
}

fn ancho(texto: &str) -> Vec<u16> {
    texto.encode_utf16().chain([0]).collect()
}

fn bien(si: i32) -> Result<(), Fallo> {
    if si == 0 { Err(que_ha_pasado()) } else { Ok(()) }
}

/// A request that got no answer. Whether it left matters when it costs money: one that may have arrived is never repeated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unanswered {
    pub why: Fallo,
    pub may_have_arrived: bool,
}

/// En las fotos nadie sale a internet: todo va al servidor de mentira, que sabe a quién se llamaba por lo que va delante
/// de la ruta. Si no lo hay, es como no tener internet.
#[cfg(feature = "manejo")]
fn a_donde(a: &Direccion) -> Result<Direccion, Fallo> {
    let mentira = std::env::var("KIRI_INTERNET").map_err(|_| Fallo::NoLlega)?;
    let suya = Direccion::de(&mentira).map_err(|_| Fallo::NoLlega)?;
    Ok(suya.con(&format!("/{}{}", a.servidor, a.ruta)))
}

#[cfg(not(feature = "manejo"))]
fn a_donde(a: &Direccion) -> Result<Direccion, Fallo> {
    Ok(a.clone())
}

pub fn pide(peticion: &Peticion) -> Result<Respuesta, Fallo> {
    let verb = if peticion.cuerpo.is_some() { "POST" } else { "GET" };
    asks(verb, peticion).map_err(|unanswered| unanswered.why)
}

/// The same with the verb said, and telling whether an unanswered request may have arrived.
pub fn asks(verb: &str, peticion: &Peticion) -> Result<Respuesta, Unanswered> {
    let mut cuerpo = vec![];
    let (estado, _) = llama(verb, peticion, None, peticion.paciencia, &mut cuerpo, |_| true, |_, _| {})?;
    Ok(Respuesta { estado, cuerpo })
}

/// Streams the response body to a callback as soon as bytes arrive. Used by the native agent for SSE,
/// so deltas reach the conversation without waiting for the whole answer. A callback error stops the request.
#[allow(dead_code)]
pub fn streams(
    peticion: &Peticion,
    silence: Duration,
    on_bytes: impl FnMut(&[u8]) -> std::io::Result<()>,
) -> Result<(u16, Option<String>), Unanswered> {
    struct Forward<F>(F);
    impl<F: FnMut(&[u8]) -> std::io::Result<()>> Write for Forward<F> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            (self.0)(bytes)?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    llama("POST", peticion, None, silence, &mut Forward(on_bytes), |_| true, |_, _| {})
}

/// The same with these bytes as they are. What they are has to be said in the headers.
#[cfg_attr(not(feature = "studio"), allow(dead_code))]
pub fn sends_bytes(verb: &str, peticion: &Peticion, bytes: &[u8]) -> Result<Respuesta, Unanswered> {
    let mut cuerpo = vec![];
    let (estado, _) = llama(verb, peticion, Some(bytes), peticion.paciencia, &mut cuerpo, |_| true, |_, _| {})?;
    Ok(Respuesta { estado, cuerpo })
}

/// Brings a file piece by piece, without having it whole in memory. `to` is only written when the answer is a 200, and
/// `progress` hears how much has come and how much there is, if they say. A big file can take long, but not go so long in
/// `silence`. Returns the status and what was written.
#[cfg_attr(not(feature = "studio"), allow(dead_code))]
pub fn downloads(
    peticion: &Peticion,
    silence: Duration,
    to: &mut impl Write,
    progress: impl FnMut(u64, Option<u64>),
) -> Result<(u16, u64), Fallo> {
    let mut counted = Counted { to, written: 0 };
    let (estado, _) = llama("GET", peticion, None, silence, &mut counted, |estado| estado == 200, progress).map_err(|unanswered| unanswered.why)?;
    Ok((estado, counted.written))
}

/// As `downloads`, saying too where a redirect points. It is not followed here: whoever asks decides.
pub fn downloads_or_moved(
    peticion: &Peticion,
    silence: Duration,
    to: &mut impl Write,
    progress: impl FnMut(u64, Option<u64>),
) -> Result<(u16, Option<String>), Fallo> {
    llama("GET", peticion, None, silence, to, |estado| estado == 200, progress).map_err(|unanswered| unanswered.why)
}

/// Where the answer says it has gone.
fn moved_to(abierta: &Asa) -> Option<String> {
    let mut letras = vec![0_u16; 8192];
    let mut ocupa = (letras.len() * 2) as u32;
    // SAFETY: writes `ocupa` bytes at most, which is what `letras` measures, and says how much it has written.
    let hay = unsafe {
        let que = WINHTTP_QUERY_LOCATION;
        WinHttpQueryHeaders(abierta.0, que, std::ptr::null(), letras.as_mut_ptr().cast(), &raw mut ocupa, std::ptr::null_mut())
    };
    (hay != 0).then(|| String::from_utf16_lossy(&letras[..ocupa as usize / 2]))
}

#[cfg_attr(not(feature = "studio"), allow(dead_code))]
struct Counted<'a, W> {
    to: &'a mut W,
    written: u64,
}

impl<W: Write> Write for Counted<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let written = self.to.write(bytes)?;
        self.written += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.to.flush()
    }
}

/// Lo que mide lo que viene, si lo dicen y no viene comprimido.
fn lo_que_mide(abierta: &Asa) -> Option<u64> {
    let numero = |cual: u32| {
        let (mut letras, mut ocupa) = ([0_u16; 32], size_of::<[u16; 32]>() as u32);
        // SAFETY: escribe como mucho lo que mide el hueco, y dice cuánto ocupa lo que ha escrito.
        let hay = unsafe {
            WinHttpQueryHeaders(abierta.0, cual, std::ptr::null(), letras.as_mut_ptr().cast(), &raw mut ocupa, std::ptr::null_mut())
        };
        (hay != 0).then(|| String::from_utf16_lossy(&letras[..ocupa as usize / 2]))
    };
    let comprimido = numero(WINHTTP_QUERY_CONTENT_ENCODING).is_some_and(|como| como.trim() != "identity");
    numero(WINHTTP_QUERY_CONTENT_LENGTH).filter(|_| !comprimido)?.trim().parse().ok()
}

/// Lo que contesten se escribe en `donde`, si con ese estado `se_escribe`.
fn llama(
    verbo: &str,
    peticion: &Peticion,
    raw: Option<&[u8]>,
    silence: Duration,
    donde: &mut dyn Write,
    se_escribe: impl FnOnce(u16) -> bool,
    mut progreso: impl FnMut(u64, Option<u64>),
) -> Result<(u16, Option<String>), Unanswered> {
    /// Que venga comprimido, si quiere: gzip y deflate.
    const COMPRIMIDO: u32 = 3;
    let antes_de_salir = |why| Unanswered { why, may_have_arrived: false };
    let ya_fuera = |why| Unanswered { why, may_have_arrived: true };
    let hasta = Instant::now() + peticion.paciencia;
    let a = &a_donde(&peticion.a).map_err(antes_de_salir)?;
    // A lo de casa se va derecho; a internet, por donde salga la persona.
    let por_donde = if a.es_de_casa() { WINHTTP_ACCESS_TYPE_NO_PROXY } else { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY };
    let (quien, servidor, ruta) = (ancho("kiri"), ancho(a.servidor.trim_matches(['[', ']'])), ancho(&a.ruta));
    let verbo = ancho(verbo);
    let nada = std::ptr::null();
    let abre = || {
        // SAFETY: todos los textos acaban en cero y viven hasta el final de la función, y cada asa se comprueba al abrirla y
        // se suelta después de las que cuelgan de ella.
        unsafe {
            let sesion = Asa::nueva(WinHttpOpen(quien.as_ptr(), por_donde, nada, nada, 0))?;
            sesion.pon(WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3);
            let millis = |time: Duration| i32::try_from(time.as_millis()).unwrap_or(i32::MAX);
            let (sends, hears) = (millis(peticion.paciencia), millis(silence.min(peticion.paciencia)));
            bien(WinHttpSetTimeouts(sesion.0, A_QUE_CONTESTE, A_QUE_CONTESTE, sends, hears))?;
            let conexion = Asa::nueva(WinHttpConnect(sesion.0, servidor.as_ptr(), a.puerto, 0))?;
            let cifrada = if a.cifrada { WINHTTP_FLAG_SECURE } else { 0 };
            let abierta =
                Asa::nueva(WinHttpOpenRequest(conexion.0, verbo.as_ptr(), ruta.as_ptr(), nada, nada, std::ptr::null(), cifrada))?;
            Ok((sesion, conexion, abierta))
        }
    };
    let (_sesion, _conexion, abierta) = abre().map_err(antes_de_salir)?;
    abierta.pon(WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER);
    // Sin esto, a quien pidiera un nombre se le podría contestar con el de la sesión de Windows.
    abierta.pon(WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION);
    abierta.pon(WINHTTP_OPTION_DECOMPRESSION, COMPRIMIDO);

    let mut cabeceras: String = peticion.cabeceras.iter().map(|(nombre, valor)| format!("{nombre}: {valor}\r\n")).collect();
    if peticion.cuerpo.is_some() {
        cabeceras.push_str("Content-Type: application/json\r\n");
    }
    if !peticion.cabeceras.iter().any(|(nombre, _)| nombre.eq_ignore_ascii_case("accept")) {
        cabeceras.push_str("Accept: application/json\r\n");
    }
    let cabeceras = ancho(&cabeceras);
    let cuerpo = raw.unwrap_or(peticion.cuerpo.as_deref().unwrap_or_default().as_bytes());
    let mide = u32::try_from(cuerpo.len()).map_err(|_| antes_de_salir(Fallo::Enorme))?;
    // SAFETY: las cabeceras miden lo que se dice, sin contar el cero del final, y tanto ellas como el cuerpo viven hasta
    // que se ha recibido la contestación.
    let sale = unsafe {
        let largo = (cabeceras.len() - 1) as u32;
        SetLastError(0);
        WinHttpSendRequest(abierta.0, cabeceras.as_ptr(), largo, cuerpo.as_ptr().cast(), mide, mide, 0)
    };
    if sale == 0 {
        // SAFETY: solo pregunta por el último fallo de este hilo.
        let cual = unsafe { GetLastError() };
        // Only these say for sure that nobody was reached.
        let nadie = matches!(
            cual,
            ERROR_WINHTTP_CANNOT_CONNECT | ERROR_WINHTTP_NAME_NOT_RESOLVED | ERROR_WINHTTP_SECURE_FAILURE
        );
        return Err(Unanswered { why: que_ha_pasado(), may_have_arrived: !nadie });
    }
    // SAFETY: ya ha salido, y no se le pasa nada más.
    bien(unsafe { WinHttpReceiveResponse(abierta.0, std::ptr::null_mut()) }).map_err(ya_fuera)?;
    let (mut estado, mut ocupa) = (0_u32, size_of::<u32>() as u32);
    // SAFETY: pide el número, y escribe cuatro bytes donde hay sitio para cuatro.
    bien(unsafe {
        let que = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(abierta.0, que, nada, (&raw mut estado).cast(), &raw mut ocupa, std::ptr::null_mut())
    })
    .map_err(ya_fuera)?;

    let moved = if (300..400).contains(&estado) { moved_to(&abierta) } else { None };
    let entero = lo_que_mide(&abierta);
    let se_escribe = se_escribe(estado as u16);
    let (mut dicho, mut trozo) = (0_u64, vec![0_u8; 64 * 1024]);
    loop {
        let mut leido = 0_u32;
        // SAFETY: escribe como mucho lo que mide el trozo, y dice cuánto.
        bien(unsafe { WinHttpReadData(abierta.0, trozo.as_mut_ptr().cast(), trozo.len() as u32, &raw mut leido) })
            .map_err(ya_fuera)?;
        if leido == 0 {
            // One cut halfway is not a whole answer.
            return if entero.is_some_and(|entero| entero != dicho) { Err(ya_fuera(Fallo::NoLlega)) } else { Ok((estado as u16, moved)) };
        }
        dicho += u64::from(leido);
        if dicho > peticion.tope as u64 {
            return Err(ya_fuera(Fallo::Enorme));
        }
        if se_escribe {
            donde.write_all(&trozo[..leido as usize]).map_err(|_| ya_fuera(Fallo::NoCabe))?;
            progreso(dicho, entero);
        }
        if Instant::now() > hasta {
            return Err(ya_fuera(Fallo::Tarda));
        }
    }
}

/// Un servidor en este ordenador que contesta lo que se le diga, para no llamar a nadie de verdad.
#[cfg(test)]
pub mod de_mentira {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::sync::mpsc::{Receiver, channel};

    /// Contesta una vez con cada una, en orden: el estado y el cuerpo. Devuelve su dirección y lo que le han pedido.
    pub fn servidor(contesta: Vec<(u16, &'static str)>) -> (String, Receiver<String>) {
        let oye = TcpListener::bind("127.0.0.1:0").unwrap();
        let direccion = format!("http://{}", oye.local_addr().unwrap());
        let (avisa, pedido) = channel();
        std::thread::spawn(move || {
            for (estado, cuerpo) in contesta {
                let Ok((mut llama, _)) = oye.accept() else { return };
                let (mut leido, mut trozo) = (vec![], [0; 4096]);
                loop {
                    let cuantos = llama.read(&mut trozo).unwrap_or(0);
                    leido.extend_from_slice(&trozo[..cuantos]);
                    let texto = String::from_utf8_lossy(&leido);
                    let entero = texto.split_once("\r\n\r\n").is_some_and(|(cabeza, dentro)| {
                        let largo = cabeza.lines().find_map(|linea| linea.to_ascii_lowercase().strip_prefix("content-length:")?.trim().parse().ok());
                        dentro.len() >= largo.unwrap_or(0)
                    });
                    if entero || cuantos == 0 {
                        break;
                    }
                }
                avisa.send(String::from_utf8_lossy(&leido).into_owned()).ok();
                let mas = if (300..400).contains(&estado) { "Location: http://127.0.0.1:9/otro\r\n" } else { "" };
                write!(llama, "HTTP/1.1 {estado} X\r\nContent-Length: {}\r\nConnection: close\r\n{mas}\r\n{cuerpo}", cuerpo.len()).ok();
            }
        });
        (direccion, pedido)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn a(direccion: &str) -> Peticion {
        let a = Direccion::de(direccion).unwrap();
        Peticion { a, cabeceras: vec![], cuerpo: None, paciencia: Duration::from_secs(5), tope: 1_000 }
    }

    #[test]
    fn pregunta_y_trae_lo_que_le_contestan() {
        let (direccion, pedido) = de_mentira::servidor(vec![(200, r#"{"data":[]}"#), (401, "no")]);
        let pide_modelos = |mas| Peticion { cabeceras: vec![("Authorization", "Bearer inventada".into())], cuerpo: mas, ..a(&format!("{direccion}/v1/models?a=b")) };
        let trae = pide(&pide_modelos(None)).unwrap();
        assert_eq!((trae.estado, trae.json()["data"].is_array()), (200, true));
        let dicho = pedido.recv().unwrap();
        assert!(dicho.starts_with("GET /v1/models?a=b HTTP/1.1\r\n") && dicho.contains("Authorization: Bearer inventada\r\n"), "{dicho}");
        let trae = pide(&pide_modelos(Some("{\"ñ\":1}".into()))).unwrap();
        assert_eq!((trae.estado, trae.cuerpo.as_slice()), (401, b"no".as_slice()));
        let dicho = pedido.recv().unwrap();
        assert!(dicho.starts_with("POST ") && dicho.ends_with("\r\n\r\n{\"ñ\":1}"), "{dicho}");
    }

    #[test]
    fn no_sigue_a_donde_le_manden_con_la_clave() {
        let (direccion, _pedido) = de_mentira::servidor(vec![(302, "")]);
        assert_eq!(pide(&a(&direccion)).unwrap().estado, 302);
    }

    #[test]
    fn si_no_hay_nadie_o_manda_de_mas_lo_dice() {
        let vacio = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        assert_eq!(pide(&a(&format!("http://{vacio}"))), Err(Fallo::NoLlega));
        let (direccion, _pedido) = de_mentira::servidor(vec![(200, "mucho más de lo que se le deja")]);
        assert_eq!(pide(&Peticion { tope: 5, ..a(&direccion) }), Err(Fallo::Enorme));
    }

    #[test]
    fn says_whether_an_unanswered_request_may_have_arrived() {
        let vacio = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let nobody = asks("POST", &Peticion { cuerpo: Some("{}".into()), ..a(&format!("http://{vacio}")) });
        assert_eq!(nobody, Err(Unanswered { why: Fallo::NoLlega, may_have_arrived: false }));
        // This one hears it whole and hangs up without a word.
        let oye = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let direccion = format!("http://{}", oye.local_addr().unwrap());
        let heard = std::thread::spawn(move || {
            use std::io::Read as _;
            let mut trozo = [0; 4096];
            oye.accept().unwrap().0.read(&mut trozo).unwrap()
        });
        let cut = asks("POST", &Peticion { cuerpo: Some("{}".into()), ..a(&direccion) }).unwrap_err();
        assert!(cut.may_have_arrived);
        assert!(heard.join().unwrap() > 0);
    }

    #[test]
    fn uses_the_verb_it_is_told() {
        let (direccion, pedido) = de_mentira::servidor(vec![(202, "{}")]);
        assert_eq!(asks("PUT", &a(&format!("{direccion}/x/cancel"))).unwrap().estado, 202);
        assert!(pedido.recv().unwrap().starts_with("PUT /x/cancel HTTP/1.1\r\n"));
    }

    #[test]
    fn a_file_is_brought_piece_by_piece_and_only_if_it_is_there() {
        let (direccion, _pedido) = de_mentira::servidor(vec![(200, "doce letras."), (404, "no está")]);
        let (mut file, mut heard) = (vec![], vec![]);
        let brought = downloads(&a(&direccion), Duration::from_secs(5), &mut file, |come, whole| heard.push((come, whole)));
        assert_eq!((brought, file.as_slice(), heard.last()), (Ok((200, 12)), b"doce letras.".as_slice(), Some(&(12, Some(12)))));
        let mut file = vec![];
        assert_eq!((downloads(&a(&direccion), Duration::from_secs(5), &mut file, |_, _| {}), file.len()), (Ok((404, 0)), 0));
    }

    #[test]
    fn half_a_file_is_not_a_file() {
        let oye = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let direccion = format!("http://{}", oye.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{Read as _, Write as _};
            let (mut llama, _) = oye.accept().unwrap();
            llama.read(&mut [0; 4096]).unwrap();
            llama.write_all(b"HTTP/1.1 200 X\r\nContent-Length: 100\r\nConnection: close\r\n\r\nhalf").unwrap();
        });
        assert_eq!(downloads(&a(&direccion), Duration::from_secs(5), &mut vec![], |_, _| {}), Err(Fallo::NoLlega));
    }

    #[test]
    fn a_file_that_stops_coming_is_not_waited_for_until_the_end() {
        let oye = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let direccion = format!("http://{}", oye.local_addr().unwrap());
        let (ends, ended) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            use std::io::{Read as _, Write as _};
            let (mut llama, _) = oye.accept().unwrap();
            llama.read(&mut [0; 4096]).unwrap();
            llama.write_all(b"HTTP/1.1 200 X\r\nContent-Length: 100\r\n\r\nhalf").unwrap();
            ended.recv().ok();
        });
        let patient = Peticion { paciencia: Duration::from_secs(20), ..a(&direccion) };
        let started = Instant::now();
        assert_eq!(downloads(&patient, Duration::from_millis(300), &mut vec![], |_, _| {}), Err(Fallo::Tarda));
        assert!(started.elapsed() < Duration::from_secs(10));
        drop(ends);
    }

    /// `prueba.sh claves por_internet_de_verdad --ignored`: solo pregunta algo público, sin clave ninguna.
    #[test]
    #[ignore = "sale a internet"]
    fn por_internet_de_verdad() {
        let trae = pide(&Peticion { tope: 32 << 20, paciencia: Duration::from_secs(60), ..a("https://models.dev/api.json") }).unwrap();
        assert_eq!(trae.estado, 200);
        assert!(trae.json()["openrouter"]["models"].is_object());
        assert_eq!(pide(&a("https://api.openai.com/v1/models")).unwrap().estado, 401);
        assert_eq!(pide(&a("https://expired.badssl.com/")), Err(Fallo::NoSeFia));
    }
}
