//! «Probar»: mirar si una clave vale sin gastar nada, traer de paso los modelos que da y decir en llano qué ha pasado.

use std::time::Duration;

use rust_i18n::t;

use super::clave::Clave;
use super::conocidos::Comprueba;
use super::direccion::Direccion;
use super::lista::{self, Suyo};
use super::proveedor::Proveedor;
use super::red::{Fallo, Peticion, Respuesta, pide};

const PACIENCIA: Duration = Duration::from_secs(20);
/// La de OpenRouter, que es la más larga, pasa de un mega.
const TOPE: usize = 16 << 20;
/// Los que sirve OpenRouter sin que nadie guarde nada. Es pública.
const SIN_GUARDAR: &str = "https://openrouter.ai/api/v1/endpoints/zdr";

/// Lo que ha salido de probar.
#[derive(Debug, Clone, PartialEq)]
pub struct Probado {
    pub dice: String,
    /// Los que ha dicho que tiene, si ha llegado a decirlo.
    pub modelos: Vec<Suyo>,
}

/// `Err` es que con esa clave no se puede usar, y por qué.
pub fn prueba(proveedor: &Proveedor, clave: Option<&Clave>) -> Result<Probado, String> {
    let Some(direccion) = proveedor.direccion() else {
        let dice = t!("key_try.cant_try");
        return Ok(Probado { dice: dice.into_owned(), modelos: vec![] });
    };
    let quien = direccion.servidor.clone();
    let falla = |fallo: Fallo| fallo.dicho(&quien);
    let en_casa = direccion.es_de_casa();
    let trae = pide(&la_lista(proveedor, &direccion, clave)).map_err(|fallo| match fallo {
        Fallo::NoLlega if en_casa => t!("key_try.nobody_there", server = quien, port = direccion.puerto).into_owned(),
        otro => falla(otro),
    })?;
    juzga(trae.estado, &quien)?;
    let Some(mut modelos) = lista::entiende(&trae.json()) else {
        return Err(t!("key_try.unexpected", server = quien).into_owned());
    };
    let segura = match proveedor.conocido().map(|uno| uno.comprueba) {
        Some(Comprueba::ConLaLista | Comprueba::NoHaceFalta) => true,
        Some(Comprueba::En(donde)) => {
            let donde = Direccion::de(donde).expect("las de kiri valen");
            juzga(pide(&con_clave(donde, clave)).map_err(falla)?.estado, &quien)?;
            true
        }
        Some(Comprueba::ConUnaVacia) => {
            vale_en_una_vacia(&direccion, clave, &quien)?;
            true
        }
        // De los demás no se sabe si la lista la da a cualquiera: se le pide otra vez, sin clave.
        None if clave.is_some() => {
            let sin = pide(&la_lista(proveedor, &direccion, None)).map_err(falla)?;
            matches!(sin.estado, 401 | 403) || distingue_la_clave(&direccion, clave, &quien)?
        }
        None => true,
    };
    if proveedor.id == "openrouter"
        && let Ok(trae) = pide(&con_clave(Direccion::de(SIN_GUARDAR).expect("vale"), None))
    {
        lista::marca_los_que_no_guardan(&mut modelos, &trae.json());
    }
    Ok(Probado { dice: lo_que_ha_salido(modelos.len(), segura, clave.is_some()), modelos })
}

fn lo_que_ha_salido(cuantos: usize, segura: bool, con_clave: bool) -> String {
    let hay = match cuantos {
        0 => t!("key_try.no_list"),
        1 => t!("key_try.one_model"),
        _ => t!("key_try.many_models", count = crate::piezas::con_puntos(cuantos as u64)),
    };
    match (con_clave, segura) {
        (true, true) => t!("key_try.key_works", there = hay),
        (true, false) => t!("key_try.answers_unsure", there = hay),
        (false, _) => t!("key_try.answers", there = hay),
    }
    .into_owned()
}

/// Lo que dice ese número, si es que no va.
fn juzga(estado: u16, quien: &str) -> Result<(), String> {
    Err(match estado {
        200..=299 => return Ok(()),
        // Google contesta 400 a una clave que no conoce.
        400 | 401 | 403 => t!("key_try.rejected", server = quien),
        402 => t!("key_try.no_credit"),
        404 | 405 => t!("key_try.nothing_there", server = quien),
        429 => t!("key_try.too_many", server = quien),
        300..=399 => t!("key_try.elsewhere", server = quien),
        500.. => t!("key_try.failing", server = quien),
        otro => t!("key_try.unclear", server = quien, code = otro),
    }
    .into_owned())
}

/// Una petición sin nada dentro no llega a ningún modelo ni gasta. Si la rechaza por la clave, no vale; si la rechaza por
/// venir vacía, la clave ya la ha dado por buena.
fn una_vacia(direccion: &Direccion, clave: Option<&Clave>) -> Result<Respuesta, Fallo> {
    pide(&Peticion { cuerpo: Some("{}".into()), ..con_clave(direccion.con("/chat/completions"), clave) })
}

fn vale_en_una_vacia(direccion: &Direccion, clave: Option<&Clave>, quien: &str) -> Result<(), String> {
    match una_vacia(direccion, clave).map_err(|fallo| fallo.dicho(quien))?.estado {
        400 | 404 | 415 | 422 => Ok(()),
        otro => juzga(otro, quien),
    }
}

/// Si sin clave la rechaza de otra manera que con ella, es que la ha mirado.
fn distingue_la_clave(direccion: &Direccion, clave: Option<&Clave>, quien: &str) -> Result<bool, String> {
    let sin = una_vacia(direccion, None).map_err(|fallo| fallo.dicho(quien))?.estado;
    if !matches!(sin, 401 | 403) {
        return Ok(false);
    }
    vale_en_una_vacia(direccion, clave, quien).map(|()| true)
}

/// La petición más barata que hay: qué modelos tiene.
fn la_lista(proveedor: &Proveedor, direccion: &Direccion, clave: Option<&Clave>) -> Peticion {
    match proveedor.id.as_str() {
        "google" => {
            let donde = Direccion::de("https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000").expect("vale");
            let cabeceras = clave.map(|clave| ("x-goog-api-key", clave.entera().to_string())).into_iter().collect();
            Peticion { cabeceras, ..con_clave(donde, None) }
        }
        "anthropic" => {
            let suya = clave.map(|clave| ("x-api-key", clave.entera().to_string()));
            let cabeceras = suya.into_iter().chain([("anthropic-version", "2023-06-01".to_string())]).collect();
            Peticion { cabeceras, ..con_clave(direccion.con("/models?limit=1000"), None) }
        }
        _ => con_clave(direccion.con("/models"), clave),
    }
}

/// Como lo piden casi todos.
fn con_clave(a: Direccion, clave: Option<&Clave>) -> Peticion {
    let cabeceras = clave.map(|clave| ("Authorization", format!("Bearer {}", clave.entera()))).into_iter().collect();
    Peticion { a, cabeceras, cuerpo: None, paciencia: PACIENCIA, tope: TOPE }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::claves::red::de_mentira::servidor;

    fn el_mio(direccion: &str) -> Proveedor {
        Proveedor::a_mano("mío", &Direccion::de(&format!("{direccion}/v1")).unwrap(), vec![])
    }

    const DOS: &str = r#"{"data":[{"id":"pan"},{"id":"hogaza"}]}"#;

    #[test]
    fn si_la_lista_pide_clave_con_ella_basta() {
        let (direccion, pedido) = servidor(vec![(200, DOS), (401, "")]);
        let clave = Clave::nueva("inventada").unwrap();
        let probado = prueba(&el_mio(&direccion), Some(&clave)).unwrap();
        assert_eq!((probado.dice.as_str(), probado.modelos.len()), ("The key works. There are 2 models.", 2));
        assert!(pedido.recv().unwrap().contains("Bearer inventada"));
        assert!(!pedido.recv().unwrap().contains("inventada"), "la segunda va sin ella");
    }

    #[test]
    fn si_la_lista_es_publica_lo_dice_una_peticion_vacia() {
        let clave = Clave::nueva("inventada").unwrap();
        let con = |vacias: [u16; 2]| {
            let (direccion, _pedido) = servidor(vec![(200, DOS), (200, DOS), (vacias[0], ""), (vacias[1], "")]);
            prueba(&el_mio(&direccion), Some(&clave)).map(|probado| probado.dice)
        };
        assert_eq!(con([401, 400]).unwrap(), "The key works. There are 2 models.");
        assert!(con([401, 401]).unwrap_err().contains("doesn't accept that key"));
        // Si a todas les dice lo mismo, no se sabe, y se cuenta así.
        assert!(con([400, 400]).unwrap().contains("doesn't say whether the key works"));
    }

    #[test]
    fn cada_tropiezo_se_dice_en_llano() {
        let con = |estado| {
            let (direccion, _pedido) = servidor(vec![(estado, "{}")]);
            prueba(&el_mio(&direccion), None).unwrap_err()
        };
        for (estado, dice) in [
            (401, "doesn't accept that key"),
            (402, "no credit"),
            (404, "nothing at that"),
            (429, "too much"),
            (301, "another address"),
            (503, "is failing"),
            // Contesta, pero no es una lista de modelos.
            (200, "OpenAI-compatible"),
        ] {
            assert!(con(estado).contains(dice), "{estado}: {}", con(estado));
        }
        let vacio = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        assert!(prueba(&el_mio(&format!("http://{vacio}")), None).unwrap_err().contains("Is it open?"));
    }

    #[test]
    fn sin_clave_no_se_habla_de_ella() {
        let (direccion, _pedido) = servidor(vec![(200, r#"{"data":[{"id":"pan"}]}"#)]);
        assert_eq!(prueba(&el_mio(&direccion), None).unwrap().dice, "It answers. There is one model.");
    }

    #[test]
    fn a_cada_uno_se_le_da_la_clave_donde_la_mira() {
        let clave = Clave::nueva("inventada").unwrap();
        let de = |id: &str| {
            let uno: Proveedor = crate::claves::conocidos::conocido(id).unwrap().into();
            la_lista(&uno, &uno.direccion().unwrap(), Some(&clave))
        };
        assert_eq!(de("mistral").cabeceras, [("Authorization", "Bearer inventada".to_string())]);
        assert_eq!(de("mistral").a.entera(), "https://api.mistral.ai/v1/models");
        assert_eq!(de("anthropic").cabeceras[0], ("x-api-key", "inventada".to_string()));
        assert_eq!(de("google").cabeceras, [("x-goog-api-key", "inventada".to_string())]);
        // En la dirección no va nunca: se queda apuntada por el camino.
        assert!(!de("google").a.entera().contains("inventada"));
    }

    /// `prueba.sh claves los_de_verdad_rechazan --ignored`: con una inventada, a ver si contestan lo que se espera.
    #[test]
    #[ignore = "sale a internet y manda una clave inventada"]
    fn los_de_verdad_rechazan_una_inventada() {
        let clave = Clave::nueva("inventada-para-una-prueba-0000").unwrap();
        for uno in &crate::claves::conocidos::CONOCIDOS {
            println!("{:<14} {:?}", uno.id, prueba(&uno.into(), Some(&clave)).map(|probado| probado.dice));
        }
    }
}
