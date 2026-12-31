//! La mesa: columnas, y en cada una, uno o varios huecos. Aquí solo está el orden; lo que hay en
//! cada hueco lo sabe el taller.

pub struct Mesa<T> {
    columnas: Vec<Columna<T>>,
    activo: Option<u64>,
    /// La pantalla del principio está delante: todo sigue en su sitio, pero no se ve.
    tapada: bool,
    siguiente: u64,
}

pub struct Columna<T> {
    pub id: u64,
    pub huecos: Vec<Hueco<T>>,
}

pub struct Hueco<T> {
    pub id: u64,
    pub cosa: T,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Donde {
    /// En lugar de lo que hay en el hueco activo.
    Aqui,
    /// En una columna nueva, a la derecha de la activa.
    AlLado,
    /// En la misma columna, debajo del activo.
    Debajo,
}

impl<T> Default for Mesa<T> {
    fn default() -> Self {
        Self { columnas: vec![], activo: None, tapada: false, siguiente: 1 }
    }
}

impl<T> Mesa<T> {
    pub fn columnas(&self) -> &[Columna<T>] {
        &self.columnas
    }

    pub fn huecos(&self) -> impl Iterator<Item = &Hueco<T>> {
        self.columnas.iter().flat_map(|columna| &columna.huecos)
    }

    pub fn cuantos(&self) -> usize {
        self.huecos().count()
    }

    pub fn activo(&self) -> Option<&Hueco<T>> {
        self.huecos().find(|hueco| Some(hueco.id) == self.activo)
    }

    /// El que tienes delante: el activo, si no lo tapa la pantalla del principio.
    pub fn delante(&self) -> Option<&Hueco<T>> {
        self.activo().filter(|_| !self.tapada)
    }

    pub fn tapada(&self) -> bool {
        self.tapada
    }

    /// Pone delante la pantalla del principio sin tocar nada. Si en la mesa no hay más que ella, no tapa nada.
    pub fn tapa(&mut self, es_ella: impl Fn(&T) -> bool) {
        let hay_mas = self.huecos().any(|hueco| !es_ella(&hueco.cosa));
        self.tapada = hay_mas;
    }

    /// Y si estaba tapada, la destapa. Devuelve si ha cambiado lo que se tiene delante.
    pub fn activa(&mut self, id: u64) -> bool {
        let cambia = (self.tapada || self.activo != Some(id)) && self.sitio(id).is_some();
        if cambia {
            (self.activo, self.tapada) = (Some(id), false);
        }
        cambia
    }

    pub fn cosa_mut(&mut self, id: u64) -> Option<&mut T> {
        self.columnas.iter_mut().flat_map(|columna| &mut columna.huecos).find(|hueco| hueco.id == id).map(|hueco| &mut hueco.cosa)
    }

    pub fn busca(&self, es: impl Fn(&T) -> bool) -> Option<u64> {
        self.huecos().find(|hueco| es(&hueco.cosa)).map(|hueco| hueco.id)
    }

    fn sitio(&self, id: u64) -> Option<(usize, usize)> {
        self.columnas.iter().enumerate().find_map(|(c, columna)| {
            columna.huecos.iter().position(|hueco| hueco.id == id).map(|h| (c, h))
        })
    }

    fn numero(&mut self) -> u64 {
        self.siguiente += 1;
        self.siguiente
    }

    /// Pone algo en la mesa y lo deja activo. Devuelve su hueco y lo que había, si se ha cambiado.
    pub fn pone(&mut self, cosa: T, donde: Donde) -> (u64, Option<T>) {
        let id = self.numero();
        let activo = self.activo.and_then(|id| self.sitio(id));
        (self.activo, self.tapada) = (Some(id), false);
        let hueco = Hueco { id, cosa };
        match (activo, donde) {
            (Some((c, h)), Donde::Aqui) => {
                let antes = std::mem::replace(&mut self.columnas[c].huecos[h], hueco);
                (id, Some(antes.cosa))
            }
            (Some((c, h)), Donde::Debajo) => {
                self.columnas[c].huecos.insert(h + 1, hueco);
                (id, None)
            }
            (activo, _) => {
                let columna = Columna { id: self.numero(), huecos: vec![hueco] };
                self.columnas.insert(activo.map_or(self.columnas.len(), |(c, _)| c + 1), columna);
                (id, None)
            }
        }
    }

    /// Quita un hueco. Si era el activo, pasa a serlo el de al lado.
    pub fn quita(&mut self, id: u64) -> Option<T> {
        let (c, h) = self.sitio(id)?;
        let quitado = self.columnas[c].huecos.remove(h);
        if self.columnas[c].huecos.is_empty() {
            self.columnas.remove(c);
        }
        if self.activo == Some(id) {
            let columna = self.columnas.get(c.min(self.columnas.len().saturating_sub(1)));
            self.activo = columna.and_then(|columna| {
                columna.huecos.get(h.min(columna.huecos.len().saturating_sub(1))).map(|hueco| hueco.id)
            });
        }
        Some(quitado.cosa)
    }

    /// El que va `paso` huecos más allá, dando la vuelta. Tapada, el mismo que se dejó: primero se vuelve a él.
    pub fn vecino(&self, paso: isize) -> Option<u64> {
        let paso = if self.tapada { 0 } else { paso };
        let ids: Vec<u64> = self.huecos().map(|hueco| hueco.id).collect();
        let aqui = ids.iter().position(|id| Some(*id) == self.activo)? as isize;
        ids.get((aqui + paso).rem_euclid(ids.len() as isize) as usize).copied()
    }

    /// Whether `mueve` would do anything: out of a stack always, and a column of its own only if there is one on that side.
    pub fn can_move(&self, id: u64, right: bool) -> bool {
        self.sitio(id).filter(|_| !self.tapada).is_some_and(|(c, _)| {
            self.columnas[c].huecos.len() > 1 || if right { c + 1 < self.columnas.len() } else { c > 0 }
        })
    }

    /// Lo lleva una columna más allá, o lo saca de su pila a una columna suya. Tapada no se mueve nada: no se vería.
    pub fn mueve(&mut self, id: u64, a_la_derecha: bool) -> bool {
        let Some((c, h)) = self.sitio(id).filter(|_| self.can_move(id, a_la_derecha)) else { return false };
        if self.columnas[c].huecos.len() > 1 {
            let hueco = self.columnas[c].huecos.remove(h);
            let columna = Columna { id: self.numero(), huecos: vec![hueco] };
            self.columnas.insert(if a_la_derecha { c + 1 } else { c }, columna);
            return true;
        }
        self.columnas.swap(c, if a_la_derecha { c + 1 } else { c - 1 });
        true
    }

    /// Whether `carry_beside` would change anything: a column of its own that is already there stays as it is.
    pub fn can_carry(&self, id: u64, target: u64, right: bool) -> bool {
        let (Some((from, _)), Some((to, _))) = (self.sitio(id).filter(|_| !self.tapada), self.sitio(target)) else {
            return false;
        };
        let there = if right { Some(to + 1) } else { to.checked_sub(1) };
        self.columnas[from].huecos.len() > 1 || (from != to && Some(from) != there)
    }

    /// Takes it to a column of its own on that side of the column of `target`, and leaves it active.
    pub fn carry_beside(&mut self, id: u64, target: u64, right: bool) -> bool {
        if !self.can_carry(id, target, right) {
            return false;
        }
        let (Some((from, h)), Some((to, _))) = (self.sitio(id), self.sitio(target)) else { return false };
        let beside = self.columnas[to].id;
        // One that is alone takes its column with it, and with it the heights kept under its number.
        let column = if self.columnas[from].huecos.len() == 1 {
            self.columnas.remove(from)
        } else {
            let hueco = self.columnas[from].huecos.remove(h);
            Columna { id: self.numero(), huecos: vec![hueco] }
        };
        let at = self.columnas.iter().position(|column| column.id == beside).map_or(self.columnas.len(), |at| at + usize::from(right));
        self.columnas.insert(at, column);
        self.activo = Some(id);
        true
    }

    /// Something new in a column of its own on that side of the column of `target`, left active.
    pub fn put_beside(&mut self, cosa: T, target: u64, right: bool) -> Option<u64> {
        let (to, _) = self.sitio(target).filter(|_| !self.tapada)?;
        let id = self.numero();
        let column = Columna { id: self.numero(), huecos: vec![Hueco { id, cosa }] };
        self.columnas.insert(to + usize::from(right), column);
        self.activo = Some(id);
        Some(id)
    }

    /// Puts it in the place of `target`, and leaves it active. Gives back what was there.
    pub fn carry_into(&mut self, id: u64, target: u64) -> Option<T> {
        if self.tapada || id == target || self.sitio(target).is_none() {
            return None;
        }
        let cosa = self.quita(id)?;
        let (c, h) = self.sitio(target)?;
        let replaced = std::mem::replace(&mut self.columnas[c].huecos[h], Hueco { id, cosa });
        self.activo = Some(id);
        Some(replaced.cosa)
    }
}

/// Cómo repartir `cuantos` huecos nuevos si en la ventana caben `caben` columnas: cuántos van en
/// cada una.
pub fn reparte(cuantos: usize, caben: usize) -> Vec<usize> {
    let columnas = caben.clamp(1, cuantos.max(1));
    (0..columnas).map(|c| cuantos / columnas + usize::from(c < cuantos % columnas)).collect()
}

/// Lo que hay que correr la mesa para ver entera una columna, corriendo lo menos posible.
/// `corrida` y lo que sale son cero o menos, como en el motor gráfico.
pub fn corre_hasta(corrida: f32, ancho: f32, izquierda: f32, derecha: f32) -> f32 {
    corrida.min(ancho - derecha).max(-izquierda)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_mesa_corre_lo_justo_para_ver_la_columna() {
        for (corrida, izquierda, derecha, queda) in [
            (0., 300., 600., 0.),      // ya se ve
            (0., 900., 1200., -200.),  // asoma por la derecha
            (-500., 300., 600., -300.), // se ha quedado a la izquierda
            (0., 600., 1900., -600.),  // no cabe entera: manda su principio
        ] {
            assert_eq!(corre_hasta(corrida, 1000., izquierda, derecha), queda, "{izquierda}-{derecha}");
        }
    }

    fn dibujo(mesa: &Mesa<&'static str>) -> String {
        mesa.columnas()
            .iter()
            .map(|c| {
                c.huecos
                    .iter()
                    .map(|h| if Some(h.id) == mesa.activo { format!("[{}]", h.cosa) } else { h.cosa.to_string() })
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn se_pone_se_cambia_y_se_quita() {
        let mut mesa = Mesa::default();
        let (a, _) = mesa.pone("a", Donde::Aqui);
        mesa.pone("b", Donde::AlLado);
        let (c, _) = mesa.pone("c", Donde::Debajo);
        assert_eq!(dibujo(&mesa), "a b/[c]");
        mesa.activa(a);
        let (d, antes) = mesa.pone("d", Donde::Aqui);
        assert_eq!((dibujo(&mesa).as_str(), antes), ("[d] b/c", Some("a")));
        mesa.pone("e", Donde::AlLado);
        assert_eq!(dibujo(&mesa), "d [e] b/c");
        mesa.activa(c);
        mesa.quita(c);
        assert_eq!(dibujo(&mesa), "d e [b]");
        mesa.quita(d);
        assert_eq!(dibujo(&mesa), "e [b]");
        for hueco in [mesa.activo, mesa.vecino(1)] {
            mesa.quita(hueco.unwrap());
        }
        assert_eq!((dibujo(&mesa).as_str(), mesa.activo.is_none()), ("", true));
    }

    #[test]
    fn se_pasea_y_se_mueve() {
        let mut mesa = Mesa::default();
        mesa.pone("a", Donde::Aqui);
        mesa.pone("b", Donde::AlLado);
        let (c, _) = mesa.pone("c", Donde::Debajo);
        let a = mesa.vecino(1).unwrap();
        assert!(mesa.activa(a) && !mesa.activa(a) && !mesa.activa(99));
        assert_eq!(mesa.vecino(-1), Some(c));
        assert!(mesa.mueve(c, true));
        assert_eq!(dibujo(&mesa), "[a] b c");
        assert!(mesa.mueve(c, false) && !mesa.mueve(a, false));
        assert_eq!(dibujo(&mesa), "[a] c b");
    }

    /// Dos hilos y estás en el segundo, con la pantalla del principio delante.
    fn tapada() -> Mesa<&'static str> {
        let mut mesa = Mesa::default();
        mesa.pone("a", Donde::Aqui);
        mesa.pone("b", Donde::AlLado);
        mesa.tapa(|cosa| *cosa == "lanzador");
        mesa
    }

    #[test]
    fn tapada_no_se_ve_nada_y_todo_sigue_en_su_sitio() {
        let mesa = tapada();
        assert!(mesa.tapada() && mesa.delante().is_none());
        assert_eq!(dibujo(&mesa), "a [b]");
    }

    #[test]
    fn si_solo_hay_un_lanzador_no_hay_nada_que_tapar() {
        let mut mesa = Mesa::default();
        mesa.pone("lanzador", Donde::Aqui);
        mesa.tapa(|cosa| *cosa == "lanzador");
        assert!(!mesa.tapada() && mesa.delante().is_some());
        mesa.pone("a", Donde::AlLado);
        mesa.tapa(|cosa| *cosa == "lanzador");
        assert!(mesa.tapada());
    }

    #[test]
    fn se_destapa_al_ir_a_cualquier_sitio() {
        let mut mesa = tapada();
        // Volver a donde se estaba también es cambiar: hasta ahora no se veía.
        let b = mesa.activo().unwrap().id;
        assert!(mesa.activa(b) && !mesa.tapada() && !mesa.activa(b));
        assert_eq!(dibujo(&mesa), "a [b]");
        let mut mesa = tapada();
        assert!(!mesa.activa(99) && mesa.tapada());
        mesa.pone("c", Donde::AlLado);
        assert_eq!((dibujo(&mesa).as_str(), mesa.tapada()), ("a b [c]", false));
    }

    #[test]
    fn tapada_no_se_mueve_nada_a_escondidas() {
        let mut mesa = tapada();
        let b = mesa.activo().unwrap().id;
        assert!(!mesa.mueve(b, false));
        assert_eq!(dibujo(&mesa), "a [b]");
        // La primera vez se vuelve a donde se estaba; de ahí ya se pasa a los demás.
        assert_eq!([mesa.vecino(1), mesa.vecino(-1)], [Some(b); 2]);
    }

    #[test]
    fn si_se_quita_algo_de_debajo_sigue_tapada() {
        let mut mesa = tapada();
        let b = mesa.activo().unwrap().id;
        assert_eq!(mesa.quita(b), Some("b"));
        assert_eq!((dibujo(&mesa).as_str(), mesa.tapada()), ("[a]", true));
    }

    /// The table with those columns, and the number of each thing by its name. The first one is active.
    fn table(columns: &[&[&'static str]]) -> (Mesa<&'static str>, impl Fn(&str) -> u64 + use<>) {
        let mut mesa = Mesa::default();
        for column in columns {
            let mut place = Donde::AlLado;
            for name in *column {
                mesa.pone(*name, place);
                place = Donde::Debajo;
            }
        }
        let ids: Vec<(&str, u64)> = mesa.huecos().map(|hueco| (hueco.cosa, hueco.id)).collect();
        mesa.activa(ids[0].1);
        (mesa, move |name: &str| ids.iter().find(|(other, _)| *other == name).unwrap().1)
    }

    #[test]
    fn can_move_says_what_mueve_does() {
        let shapes: [&[&[&str]]; 4] = [&[&["a"]], &[&["a"], &["b"]], &[&["a"], &["b"], &["c"]], &[&["a"], &["b", "c"]]];
        for shape in shapes {
            for name in shape.concat() {
                for right in [false, true] {
                    let (mut mesa, id) = table(shape);
                    let said = mesa.can_move(id(name), right);
                    let before = dibujo(&mesa);
                    assert_eq!(said, mesa.mueve(id(name), right), "{shape:?} {name} {right}");
                    assert_eq!(said, dibujo(&mesa) != before, "{shape:?} {name} {right}");
                }
            }
        }
        let (mesa, id) = table(&[&["a"]]);
        assert!(!mesa.can_move(id("a"), false) && !mesa.can_move(id("a"), true) && !mesa.can_move(99, true));
        let (mesa, id) = table(&[&["a"], &["b"]]);
        assert!(!mesa.can_move(id("a"), false) && mesa.can_move(id("a"), true));
        let (mesa, id) = table(&[&["a", "b"]]);
        assert!(mesa.can_move(id("a"), false) && mesa.can_move(id("b"), true));
        let covered = tapada();
        let b = covered.activo().unwrap().id;
        assert!(!covered.can_move(b, false));
    }

    #[test]
    fn carried_to_a_side_of_another() {
        for (shape, what, target, right, then) in [
            // The edges, and from one end to the other.
            (&[&["a"][..], &["b"], &["c"]][..], "c", "a", false, "[c] a b"),
            (&[&["a"], &["b"], &["c"]], "a", "c", true, "b c [a]"),
            (&[&["a"], &["b"], &["c"]], "a", "c", false, "b [a] c"),
            (&[&["a"], &["b"]], "b", "a", false, "[b] a"),
            // Out of a stack, beside another column and beside its own.
            (&[&["a", "b"], &["c"]], "b", "c", true, "a c [b]"),
            (&[&["a", "b"], &["c"]], "b", "a", false, "[b] a c"),
            (&[&["a", "b"]], "a", "a", true, "b [a]"),
            (&[&["a", "b"]], "a", "a", false, "[a] b"),
            (&[&["a"], &["b", "c"]], "a", "b", true, "b/c [a]"),
        ] {
            let (mut mesa, id) = table(shape);
            assert!(mesa.can_carry(id(what), id(target), right), "{shape:?} {what} {target} {right}");
            assert!(mesa.carry_beside(id(what), id(target), right));
            assert_eq!(dibujo(&mesa), then, "{shape:?} {what} {target} {right}");
        }
    }

    #[test]
    fn where_nothing_would_change_nothing_is_done() {
        for (shape, what, target, right) in [
            (&[&["a"][..]][..], "a", "a", false),
            (&[&["a"]], "a", "a", true),
            (&[&["a"], &["b"]], "a", "a", true),
            // Already on that side of it.
            (&[&["a"], &["b"]], "a", "b", false),
            (&[&["a"], &["b"]], "b", "a", true),
            (&[&["a"], &["b", "c"]], "a", "c", false),
        ] {
            let (mut mesa, id) = table(shape);
            let before = dibujo(&mesa);
            assert!(!mesa.can_carry(id(what), id(target), right), "{shape:?} {what} {target} {right}");
            assert!(!mesa.carry_beside(id(what), id(target), right));
            assert_eq!(dibujo(&mesa), before);
        }
        let (mut mesa, id) = table(&[&["a"], &["b"]]);
        assert!(!mesa.carry_beside(99, id("a"), true) && !mesa.carry_beside(id("a"), 99, true));
        assert!(mesa.put_beside("x", 99, true).is_none());
        assert!(mesa.carry_into(99, id("a")).is_none() && mesa.carry_into(id("a"), 99).is_none());
        assert!(mesa.carry_into(id("a"), id("a")).is_none());
        assert_eq!(dibujo(&mesa), "[a] b");
    }

    #[test]
    fn something_new_goes_to_either_side_and_something_there_can_take_a_place() {
        let (mut mesa, id) = table(&[&["a"], &["b", "c"]]);
        mesa.put_beside("left", id("c"), false);
        assert_eq!(dibujo(&mesa), "a [left] b/c");
        mesa.put_beside("right", id("a"), true);
        assert_eq!(dibujo(&mesa), "a [right] left b/c");
        assert_eq!(mesa.carry_into(id("c"), id("a")), Some("a"));
        assert_eq!(dibujo(&mesa), "[c] right left b");
        assert_eq!(mesa.busca(|name| *name == "c"), Some(id("c")));
    }

    #[test]
    fn covered_nothing_is_carried_behind_your_back() {
        let mut mesa = tapada();
        let b = mesa.activo().unwrap().id;
        let a = mesa.busca(|name| *name == "a").unwrap();
        assert!(!mesa.can_carry(b, a, false) && !mesa.carry_beside(b, a, false));
        assert!(mesa.put_beside("x", a, false).is_none() && mesa.carry_into(b, a).is_none());
        assert_eq!(dibujo(&mesa), "a [b]");
    }

    #[test]
    fn reparte_en_lo_que_cabe() {
        assert_eq!(reparte(3, 5), [1, 1, 1]);
        assert_eq!(reparte(5, 2), [3, 2]);
        assert_eq!(reparte(2, 0), [2]);
    }
}
