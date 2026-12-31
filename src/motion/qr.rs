//! The code a phone's camera is pointed at. Always black on white, which every camera reads.

use gpui_kit::*;
use qrcodegen::{QrCode, QrCodeEcc};

/// How much has to stay blank around it so that the camera knows where it starts.
const ORLA: u32 = 4;

/// The black squares of each row, joining those that follow each other: that way no line shows between two.
#[derive(Debug, Clone, PartialEq)]
pub struct Codigo {
    lado: u32,
    /// In which row, from which one and how many.
    tiras: Vec<(u32, u32, u32)>,
}

impl Codigo {
    /// `None` if it fits in none.
    pub fn de(texto: &str) -> Option<Self> {
        let codigo = QrCode::encode_text(texto, QrCodeEcc::Medium).ok()?;
        let lado = codigo.size() as u32;
        let negro = |x: u32, y: u32| codigo.get_module(x as i32, y as i32);
        let mut tiras: Vec<(u32, u32, u32)> = vec![];
        for y in 0..lado {
            for x in (0..lado).filter(|x| negro(*x, y)) {
                match tiras.last_mut() {
                    Some((fila, desde, cuantos)) if *fila == y && *desde + *cuantos == x => *cuantos += 1,
                    _ => tiras.push((y, x, 1)),
                }
            }
        }
        Some(Self { lado, tiras })
    }

    /// A square that wide, with its blank border.
    pub fn pinta(&self, mide: Pixels) -> impl IntoElement + use<> {
        let Self { lado, tiras } = self.clone();
        let pinta = move |zona: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
            let escala = window.scale_factor();
            let (cuadro, margen) = reparte(f32::from(zona.size.width) * escala, lado);
            let en = |cuantos: u32| px((margen + cuadro * cuantos as f32) / escala);
            let mide = |cuantos: u32| px(cuadro * cuantos as f32 / escala);
            for (fila, desde, cuantos) in &tiras {
                let sitio = zona.origin + point(en(*desde), en(*fila));
                window.paint_quad(fill(Bounds::new(sitio, size(mide(*cuantos), mide(1))), black()));
            }
        };
        div().flex_none().size(mide).rounded(px(8.)).bg(white()).child(canvas(|_, _, _| {}, pinta).size_full())
    }
}

/// How big each square is and where the first one starts, in screen pixels and without splitting any.
fn reparte(mide: f32, lado: u32) -> (f32, f32) {
    let cuadro = (mide / (lado + 2 * ORLA) as f32).floor().max(1.);
    (cuadro, ((mide - cuadro * lado as f32) / 2.).floor())
}

#[cfg(test)]
mod pruebas {
    use super::{Codigo, reparte};

    #[test]
    fn un_enlace_sale_con_sus_tres_esquinas() {
        let codigo = Codigo::de("https://claude.ai/code/session_01ABCdefGHIjklMNOpqrSTUv").unwrap();
        // The top line of the first corner, and that of the second, which ends at the edge.
        let arriba: Vec<_> = codigo.tiras.iter().filter(|(fila, _, _)| *fila == 0).copied().collect();
        assert_eq!(arriba.first(), Some(&(0, 0, 7)));
        assert_eq!(arriba.last(), Some(&(0, codigo.lado - 7, 7)));
        assert!(codigo.tiras.contains(&(codigo.lado - 1, 0, 7)));
        assert_eq!(Codigo::de(&"a".repeat(5_000)), None);
    }

    #[test]
    fn los_cuadros_no_se_parten_y_queda_su_orla() {
        for mide in [164., 205., 246., 328.] {
            let (cuadro, margen) = reparte(mide, 33);
            assert_eq!((cuadro.fract(), margen.fract()), (0., 0.));
            assert!(margen >= 4. * cuadro - 1. && margen + cuadro * 33. <= mide, "{mide}: {cuadro} {margen}");
        }
    }
}
