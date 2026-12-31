//! Dónde se guardan las claves: en el Administrador de credenciales de Windows, que las cifra con la sesión de la
//! persona. En los archivos de kiri no hay ninguna.
//!
//! Se leen cada vez que hacen falta y se sueltan: kiri no se las queda.

use super::clave::Clave;

/// Lo que no ha podido hacerse, dicho para la persona.
pub type Fallo = String;

/// The one kept by kiri. With nothing at all under its name, the one kept when the program was called Lup, which is only
/// ever read: Lup may still be using it.
pub fn lee(id: &str) -> Option<Clave> {
    let ours = nombre(id);
    if donde::hay(&ours) { donde::lee(&ours) } else { donde::lee(&de_antes(id)) }
}

pub fn guarda(id: &str, clave: &Clave) -> Result<(), Fallo> {
    donde::guarda(&nombre(id), clave)
}

/// Si ya no estaba, bien también. If there is one from before, an empty mark is left in kiri's place: with nothing there,
/// the old one would come back.
pub fn quita(id: &str) -> Result<(), Fallo> {
    let ours = nombre(id);
    if donde::hay(&de_antes(id)) { donde::marca(&ours) } else { donde::quita(&ours) }
}

/// Con el que sale en el Administrador de credenciales, para que la persona sepa de quién es.
fn nombre(id: &str) -> String {
    format!("kiri/clave/{id}")
}

/// The name it was kept under when the program was called Lup.
fn de_antes(id: &str) -> String {
    format!("Lup/clave/{id}")
}

/// What the empty mark holds: a blank, which no key is, so it reads as "no key".
const BLANK: &[u8] = b" ";

/// Las pruebas no escriben en el de verdad: se quedan con uno suyo.
#[cfg(any(test, feature = "manejo"))]
use de_mentira as donde;
#[cfg(not(any(test, feature = "manejo")))]
use de_windows as donde;

#[cfg_attr(any(test, feature = "manejo"), allow(dead_code))]
mod de_windows {
    use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, FILETIME, GetLastError};
    use windows_sys::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW,
    };

    use rust_i18n::t;

    use super::{BLANK, Clave, Fallo};

    fn ancho(texto: &str) -> Vec<u16> {
        texto.encode_utf16().chain([0]).collect()
    }

    pub fn lee(nombre: &str) -> Option<Clave> {
        let nombre = ancho(nombre);
        let mut traida: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: el nombre acaba en cero y vive toda la llamada; si va bien, deja en `traida` algo que hay que soltar.
        if unsafe { CredReadW(nombre.as_ptr(), CRED_TYPE_GENERIC, 0, &raw mut traida) } == 0 {
            return None;
        }
        // SAFETY: ha ido bien, así que apunta a una credencial entera, y su contenido mide lo que dice.
        let clave = unsafe {
            let (donde, mide) = ((*traida).CredentialBlob, (*traida).CredentialBlobSize as usize);
            let bytes = if donde.is_null() { &[] } else { std::slice::from_raw_parts(donde, mide) };
            std::str::from_utf8(bytes).ok().and_then(Clave::nueva)
        };
        // SAFETY: es lo que ha dado `CredReadW`, y ya no se usa.
        unsafe { CredFree(traida.cast()) };
        clave
    }

    /// Whether there is anything under that name, an empty mark too. One that Windows does not let be read counts: only
    /// what is surely not there lets the old one through.
    pub fn hay(nombre: &str) -> bool {
        let nombre = ancho(nombre);
        let mut traida: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: as in `lee`.
        if unsafe { CredReadW(nombre.as_ptr(), CRED_TYPE_GENERIC, 0, &raw mut traida) } == 0 {
            // SAFETY: solo pregunta por el último fallo de este hilo.
            return unsafe { GetLastError() } != ERROR_NOT_FOUND;
        }
        // SAFETY: es lo que ha dado `CredReadW`, y ya no se usa.
        unsafe { CredFree(traida.cast()) };
        true
    }

    pub fn guarda(nombre: &str, clave: &Clave) -> Result<(), Fallo> {
        escribe(nombre, clave.entera().as_bytes())
    }

    pub fn marca(nombre: &str) -> Result<(), Fallo> {
        escribe(nombre, BLANK)
    }

    fn escribe(nombre: &str, bytes: &[u8]) -> Result<(), Fallo> {
        let (mut nombre, mut de_quien) = (ancho(nombre), ancho("kiri"));
        let credencial = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: nombre.as_mut_ptr(),
            Comment: std::ptr::null_mut(),
            LastWritten: FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 },
            CredentialBlobSize: bytes.len() as u32,
            CredentialBlob: bytes.as_ptr().cast_mut(),
            // Solo en este ordenador: que no viaje a otros con la cuenta de Windows.
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: std::ptr::null_mut(),
            UserName: de_quien.as_mut_ptr(),
        };
        // SAFETY: los textos acaban en cero y todo vive hasta que vuelve; de la clave solo lee.
        if unsafe { CredWriteW(&raw const credencial, 0) } == 0 {
            // SAFETY: solo pregunta por el último fallo de este hilo.
            let porque = std::io::Error::from_raw_os_error(unsafe { GetLastError() } as i32);
            return Err(t!("keys.not_saved", why = porque).into_owned());
        }
        Ok(())
    }

    pub fn quita(nombre: &str) -> Result<(), Fallo> {
        let nombre = ancho(nombre);
        // SAFETY: el nombre acaba en cero y vive toda la llamada.
        if unsafe { CredDeleteW(nombre.as_ptr(), CRED_TYPE_GENERIC, 0) } != 0 {
            return Ok(());
        }
        // SAFETY: solo pregunta por el último fallo de este hilo.
        match unsafe { GetLastError() } {
            ERROR_NOT_FOUND => Ok(()),
            porque => Err(t!("keys.not_removed", why = std::io::Error::from_raw_os_error(porque as i32)).into_owned()),
        }
    }
}

/// Un archivo en la carpeta de usar y tirar de cada prueba. Así también se ve que siguen al volver a abrir kiri.
#[cfg(any(test, feature = "manejo"))]
mod de_mentira {
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::Mutex;

    use super::{BLANK, Clave, Fallo};
    use crate::guardado;

    static DE_UNA_EN_UNA: Mutex<()> = Mutex::new(());

    /// En las pruebas sueltas no hay carpeta de datos: cada programa tiene el suyo.
    fn archivo() -> PathBuf {
        match std::env::var_os("KIRI_DATOS") {
            Some(_) => guardado::sitio().join("almacen-de-mentira.json"),
            None => std::env::temp_dir().join(format!("kiri-almacen-{}.json", std::process::id())),
        }
    }

    fn todas() -> BTreeMap<String, String> {
        std::fs::read(archivo()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    fn cambia(como: impl FnOnce(&mut BTreeMap<String, String>)) -> Result<(), Fallo> {
        let _solo_uno = DE_UNA_EN_UNA.lock().unwrap_or_else(|roto| roto.into_inner());
        let mut todas = todas();
        como(&mut todas);
        let escrito = serde_json::to_vec(&todas).expect("textos");
        std::fs::write(archivo(), escrito).map_err(|error| error.to_string())
    }

    pub fn lee(nombre: &str) -> Option<Clave> {
        // Without waiting its turn, it could find the file halfway through being written.
        let _solo_uno = DE_UNA_EN_UNA.lock().unwrap_or_else(|roto| roto.into_inner());
        Clave::nueva(todas().get(nombre)?)
    }

    pub fn hay(nombre: &str) -> bool {
        let _solo_uno = DE_UNA_EN_UNA.lock().unwrap_or_else(|roto| roto.into_inner());
        todas().contains_key(nombre)
    }

    pub fn guarda(nombre: &str, clave: &Clave) -> Result<(), Fallo> {
        cambia(|todas| drop(todas.insert(nombre.into(), clave.entera().into())))
    }

    pub fn marca(nombre: &str) -> Result<(), Fallo> {
        cambia(|todas| drop(todas.insert(nombre.into(), String::from_utf8_lossy(BLANK).into_owned())))
    }

    pub fn quita(nombre: &str) -> Result<(), Fallo> {
        cambia(|todas| drop(todas.remove(nombre)))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_guarda_se_cambia_y_se_quita() {
        let clave = |cual: &str| Clave::nueva(cual).unwrap();
        assert_eq!(lee("prueba-almacen"), None);
        guarda("prueba-almacen", &clave("una-inventada")).unwrap();
        guarda("prueba-almacen", &clave("otra-inventada")).unwrap();
        assert_eq!(lee("prueba-almacen"), Some(clave("otra-inventada")));
        quita("prueba-almacen").unwrap();
        assert_eq!(lee("prueba-almacen"), None);
        // Quitarla dos veces no es un fallo.
        quita("prueba-almacen").unwrap();
    }

    /// One that Lup left, as Lup left it.
    fn of_lup(id: &str, key: &str) -> Clave {
        let key = Clave::nueva(key).unwrap();
        donde::guarda(&format!("Lup/clave/{id}"), &key).unwrap();
        key
    }

    #[test]
    fn a_key_saved_in_lup_is_used_until_kiri_has_its_own() {
        let old = of_lup("before-fallback", "invented-old-key");
        assert_eq!(lee("before-fallback"), Some(old.clone()));
        let new = Clave::nueva("invented-new-key").unwrap();
        guarda("before-fallback", &new).unwrap();
        assert_eq!(lee("before-fallback"), Some(new));
        assert_eq!(donde::lee("Lup/clave/before-fallback"), Some(old));
    }

    #[test]
    fn a_key_removed_in_kiri_does_not_come_back_from_lup_and_lups_stays() {
        let old = of_lup("before-removed", "invented-old-key");
        // Twice: without one of kiri's, and with one.
        for own in [false, true] {
            if own {
                guarda("before-removed", &Clave::nueva("invented-new-key").unwrap()).unwrap();
            }
            quita("before-removed").unwrap();
            quita("before-removed").unwrap();
            assert_eq!(lee("before-removed"), None, "{own}");
            assert!(donde::hay("kiri/clave/before-removed"), "an empty mark is left");
            assert_eq!(donde::lee("Lup/clave/before-removed"), Some(old.clone()));
        }
        // Saved again, it takes the mark's place.
        let again = Clave::nueva("invented-again-key").unwrap();
        guarda("before-removed", &again).unwrap();
        assert_eq!(lee("before-removed"), Some(again));
        assert_eq!(donde::lee("Lup/clave/before-removed"), Some(old));
    }

    #[test]
    fn without_one_from_lup_removing_leaves_no_mark() {
        guarda("never-in-lup", &Clave::nueva("invented-new-key").unwrap()).unwrap();
        quita("never-in-lup").unwrap();
        assert!(!donde::hay("kiri/clave/never-in-lup") && !donde::hay("Lup/clave/never-in-lup"));
    }

    /// `prueba.sh claves en_el_administrador_de_verdad --ignored`
    #[test]
    #[ignore = "escribe en el Administrador de credenciales de Windows, y luego lo quita"]
    fn en_el_administrador_de_verdad_tambien() {
        let nombre = format!("kiri/prueba/{}", std::process::id());
        let clave = Clave::nueva("inventada-para-una-prueba-0000").unwrap();
        let hecho = de_windows::guarda(&nombre, &clave);
        let leida = de_windows::lee(&nombre);
        let marked = (de_windows::marca(&nombre), de_windows::hay(&nombre), de_windows::lee(&nombre));
        let quitada = de_windows::quita(&nombre);
        assert_eq!((hecho, leida, quitada), (Ok(()), Some(clave), Ok(())));
        assert_eq!(marked, (Ok(()), true, None));
        assert!(!de_windows::hay(&nombre));
        assert_eq!(de_windows::lee(&nombre), None);
        assert_eq!(de_windows::quita(&nombre), Ok(()));
    }
}
