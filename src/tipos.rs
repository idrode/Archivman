//! Tipo de cada PDF: eléctrico, hidráulico, neumático o manual.
//!
//! Se decide, por este orden: lo que diga la ficha de la máquina
//! (`Tipo hidraulico.pdf: hidráulico`), el nombre del archivo, su carpeta
//! (`variadores/`, `manuales/`: manual) y, si no, las palabras del contenido.
//! Si nada lo deja claro, el PDF queda sin tipo.

use crate::tokens::normalizar;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tipo {
    Electrico,
    Hidraulico,
    Neumatico,
    Manual,
}

pub const TODOS: [Tipo; 4] = [
    Tipo::Electrico,
    Tipo::Hidraulico,
    Tipo::Neumatico,
    Tipo::Manual,
];

impl Tipo {
    /// Clave sin acentos que se guarda en el índice y va en las URL.
    pub fn clave(self) -> &'static str {
        match self {
            Tipo::Electrico => "electrico",
            Tipo::Hidraulico => "hidraulico",
            Tipo::Neumatico => "neumatico",
            Tipo::Manual => "manual",
        }
    }

    /// Nombre para enseñar.
    pub fn nombre(self) -> &'static str {
        match self {
            Tipo::Electrico => "eléctrico",
            Tipo::Hidraulico => "hidráulico",
            Tipo::Neumatico => "neumático",
            Tipo::Manual => "manual",
        }
    }

    pub fn de_clave(clave: &str) -> Option<Self> {
        TODOS.into_iter().find(|t| t.clave() == clave)
    }

    /// Tipo escrito por el usuario, en español, francés, inglés o italiano y
    /// con o sin acentos: `eléctrico`, `électrique`, `elec`, `elettrico`,
    /// `hydraulique`, `idraulico`, `pneumatic`...
    pub fn interpretar(texto: &str) -> Option<Self> {
        let t = normalizar(texto.trim());
        let empieza = |prefijos: &[&str]| prefijos.iter().any(|p| t.starts_with(p));
        if t.len() < 3 {
            None
        } else if empieza(&["elec", "elet"]) {
            Some(Tipo::Electrico)
        } else if empieza(&["hidr", "hydr", "idr"]) {
            Some(Tipo::Hidraulico)
        } else if empieza(&["neum", "pneu"]) {
            Some(Tipo::Neumatico)
        } else if empieza(&["man", "notice", "instruc", "istruz"]) {
            Some(Tipo::Manual)
        } else {
            None
        }
    }
}

/// Partes del nombre de archivo que dicen el tipo.
const NOMBRES: [(Tipo, &[&str]); 4] = [
    (
        Tipo::Electrico,
        &["electr", "elec", "elettr", "wiring", "schaltplan"],
    ),
    (Tipo::Hidraulico, &["hidraul", "hydraul", "idraul"]),
    (Tipo::Neumatico, &["neumat", "pneumat"]),
    (
        Tipo::Manual,
        &[
            "manual",
            "manuel",
            "notice",
            "instruc",
            "istruz",
            "anleitung",
        ],
    ),
];

/// Tipo por el nombre del archivo (`electrico.pdf`, `Hydraulique-P7.pdf`).
/// Si el nombre apunta a dos tipos (`electrohidraulico.pdf`), ninguno.
pub fn por_nombre(archivo: &str) -> Option<Tipo> {
    let nombre = normalizar(archivo.rsplit('/').next().unwrap_or(archivo));
    // «electrovalvulas» habla de hidráulica: solo cuenta si no hay otro tipo
    let encontrados: Vec<Tipo> = NOMBRES
        .iter()
        .filter(|(_, partes)| partes.iter().any(|p| nombre.contains(p)))
        .map(|(t, _)| *t)
        .collect();
    match encontrados.as_slice() {
        [uno] => Some(*uno),
        _ => None,
    }
}

/// Principio del nombre de las carpetas que solo llevan manuales (`Manuales`,
/// `variadores`, `variateurs-2`).
const CARPETAS_MANUALES: [&str; 9] = [
    "manual",
    "manuel",
    "notice",
    "instruc",
    "istruz",
    "variador",
    "variateur",
    "variator",
    "inverter",
];

/// Tipo por las carpetas en las que está, y cuál lo dice. Solo manual: un
/// esquema se reconoce mejor por su nombre o su contenido.
pub fn por_carpeta<'a>(mut carpetas: impl Iterator<Item = &'a str>) -> Option<(Tipo, &'a str)> {
    carpetas
        .find(|c| {
            let c = normalizar(c);
            CARPETAS_MANUALES.iter().any(|p| c.starts_with(p))
        })
        .map(|c| (Tipo::Manual, c))
}

/// Frases que dicen el tipo casi seguro (cuentan como varias palabras).
const FRASES: [(Tipo, &[&str]); 4] = [
    (
        Tipo::Electrico,
        &[
            "esquema electrico",
            "esquemas electricos",
            "schema electrique",
            "schemas electriques",
            "electrical diagram",
            "electrical schematic",
            "wiring diagram",
            "circuit diagram",
            "schema elettrico",
            "schemi elettrici",
        ],
    ),
    (
        Tipo::Hidraulico,
        &[
            "esquema hidraulico",
            "esquemas hidraulicos",
            "schema hydraulique",
            "schemas hydrauliques",
            "hydraulic diagram",
            "hydraulic schematic",
            "hydraulic circuit",
            "circuito hidraulico",
            "circuit hydraulique",
            "schema idraulico",
            "schemi idraulici",
            "circuito idraulico",
        ],
    ),
    (
        Tipo::Neumatico,
        &[
            "esquema neumatico",
            "schema pneumatique",
            "pneumatic diagram",
            "pneumatic schematic",
            "aire comprimido",
            "air comprime",
            "compressed air",
            "schema pneumatico",
            "aria compressa",
        ],
    ),
    (
        Tipo::Manual,
        &[
            "manual de instrucciones",
            "manual de usuario",
            "manual de mantenimiento",
            "manual de uso",
            "manuel d utilisation",
            "notice d utilisation",
            "notice d instructions",
            "mode d emploi",
            "operating instructions",
            "instruction manual",
            "user manual",
            "operating manual",
            "manuale d uso",
            "manuale di istruzioni",
            "manuale istruzioni",
            "manuale utente",
            "manuale di manutenzione",
            "istruzioni per l uso",
        ],
    ),
];

/// Palabras que suelen salir en cada tipo de documento.
const PALABRAS: [(Tipo, &[&str]); 4] = [
    (
        Tipo::Electrico,
        &[
            "contactor",
            "contacteur",
            "rele",
            "relais",
            "relay",
            "interruptor",
            "disjoncteur",
            "seccionador",
            "sectionneur",
            "guardamotor",
            "borne",
            "bornes",
            "bornier",
            "terminal",
            "cable",
            "cablage",
            "fusible",
            "fuse",
            "transformador",
            "transformateur",
            "plc",
            "automata",
            "automate",
            "bobina",
            "bobine",
            "electrico",
            "electrique",
            "electrical",
            "contattore",
            "interruttore",
            "sezionatore",
            "morsetto",
            "morsettiera",
            "cavo",
            "fusibile",
            "trasformatore",
            "elettrico",
            "elettrica",
        ],
    ),
    (
        Tipo::Hidraulico,
        &[
            "bomba",
            "pompe",
            "pump",
            "cilindro",
            "verin",
            "cylinder",
            "valvula",
            "valve",
            "distribuidor",
            "distributeur",
            "presostato",
            "pressostat",
            "bar",
            "aceite",
            "huile",
            "oil",
            "deposito",
            "reservoir",
            "filtro",
            "filtre",
            "acumulador",
            "accumulateur",
            "caudal",
            "debit",
            "hidraulico",
            "hidraulica",
            "hydraulique",
            "hydraulic",
            "pompa",
            "valvola",
            "distributore",
            "pressostato",
            "olio",
            "serbatoio",
            "accumulatore",
            "portata",
            "idraulico",
            "idraulica",
        ],
    ),
    (
        Tipo::Neumatico,
        &[
            "neumatico",
            "neumatica",
            "pneumatique",
            "pneumatic",
            "compresor",
            "compresseur",
            "compressor",
            "pneumatico",
            "pneumatica",
            "compressore",
        ],
    ),
    (
        Tipo::Manual,
        &[
            "manual",
            "manuel",
            "instrucciones",
            "instructions",
            "mantenimiento",
            "entretien",
            "maintenance",
            "capitulo",
            "chapitre",
            "chapter",
            "manuale",
            "istruzioni",
            "manutenzione",
            "capitolo",
        ],
    ),
];

/// Lo que vale una frase frente a una palabra suelta.
const PESO_FRASE: usize = 10;
/// Puntos mínimos para decidir por el contenido.
const MINIMO: usize = 3;

/// Tipo por el contenido y el porqué (`«esquema electrico» ×3, contactor ×2`).
/// Gana el que más puntos tenga si saca al menos 1,5 veces al segundo.
pub fn por_contenido<'a>(paginas: impl IntoIterator<Item = &'a str>) -> Option<(Tipo, String)> {
    let mut palabras: Vec<String> = Vec::new();
    for p in paginas {
        palabras.extend(
            normalizar(p)
                .split(|c: char| !c.is_alphanumeric())
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        );
    }
    let junto = format!(" {} ", palabras.join(" "));
    /// (palabra o frase, puntos)
    type Cuenta = Vec<(String, usize)>;
    let mut puntos: Vec<(Tipo, usize, Cuenta)> = Vec::new();
    for ((tipo, frases), (_, sueltas)) in FRASES.iter().zip(PALABRAS.iter()) {
        let mut cuenta: Cuenta = Vec::new();
        let mut total = 0;
        for f in *frases {
            let n = junto.matches(&format!(" {f} ")).count();
            if n > 0 {
                total += n * PESO_FRASE;
                cuenta.push((format!("«{f}»"), n * PESO_FRASE));
            }
        }
        for s in *sueltas {
            let n = palabras.iter().filter(|p| p == s).count();
            if n > 0 {
                total += n;
                cuenta.push((s.to_string(), n));
            }
        }
        cuenta.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        puntos.push((*tipo, total, cuenta));
    }
    puntos.sort_by_key(|p| std::cmp::Reverse(p.1));
    let (tipo, total, cuenta) = &puntos[0];
    let segundo = puntos[1].1;
    if *total < MINIMO || *total * 2 < segundo * 3 {
        return None;
    }
    let porque = cuenta
        .iter()
        .take(3)
        .map(|(p, n)| {
            // Las frases se cuentan en apariciones, no en puntos
            if p.starts_with('«') {
                format!("{p} ×{}", n / PESO_FRASE)
            } else {
                format!("{p} ×{n}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some((*tipo, porque))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpreta_lo_escrito() {
        for (t, tipo) in [
            ("eléctrico", Tipo::Electrico),
            ("Électrique", Tipo::Electrico),
            ("elec", Tipo::Electrico),
            ("hidráulico", Tipo::Hidraulico),
            ("hydraulique", Tipo::Hidraulico),
            ("NEUMÁTICO", Tipo::Neumatico),
            ("pneumatique", Tipo::Neumatico),
            ("manual", Tipo::Manual),
            ("manuel", Tipo::Manual),
            ("elettrico", Tipo::Electrico),
            ("idraulico", Tipo::Hidraulico),
            ("pneumatico", Tipo::Neumatico),
            ("manuale", Tipo::Manual),
            ("istruzioni", Tipo::Manual),
        ] {
            assert_eq!(Tipo::interpretar(t), Some(tipo), "{t}");
        }
        assert_eq!(Tipo::interpretar("el"), None);
        assert_eq!(Tipo::interpretar("plano"), None);
        for t in TODOS {
            assert_eq!(Tipo::de_clave(t.clave()), Some(t));
            assert_eq!(Tipo::interpretar(t.nombre()), Some(t));
        }
    }

    #[test]
    fn tipo_por_nombre() {
        assert_eq!(por_nombre("electrico.pdf"), Some(Tipo::Electrico));
        assert_eq!(
            por_nombre("Esquema Eléctrico P15.pdf"),
            Some(Tipo::Electrico)
        );
        assert_eq!(por_nombre("docs/hidraulico.pdf"), Some(Tipo::Hidraulico));
        assert_eq!(por_nombre("Schéma hydraulique.pdf"), Some(Tipo::Hidraulico));
        assert_eq!(por_nombre("pneumatique.pdf"), Some(Tipo::Neumatico));
        assert_eq!(por_nombre("Manual_instrucciones.pdf"), Some(Tipo::Manual));
        assert_eq!(por_nombre("Schema elettrico.pdf"), Some(Tipo::Electrico));
        assert_eq!(por_nombre("idraulico_P7.pdf"), Some(Tipo::Hidraulico));
        assert_eq!(por_nombre("Manuale istruzioni.pdf"), Some(Tipo::Manual));
        assert_eq!(por_nombre("schema.pdf"), None);
        assert_eq!(por_nombre("electrohidraulico.pdf"), None);
        // La carpeta no cuenta, solo el nombre
        assert_eq!(por_nombre("hidraulica/planos.pdf"), None);
    }

    #[test]
    fn tipo_por_carpeta() {
        let de = |c: &[&'static str]| por_carpeta(c.iter().copied());
        assert_eq!(
            de(&["puller", "variadores"]),
            Some((Tipo::Manual, "variadores"))
        );
        assert_eq!(de(&["Manuales"]), Some((Tipo::Manual, "Manuales")));
        assert_eq!(de(&["Variateurs", "x"]), Some((Tipo::Manual, "Variateurs")));
        assert_eq!(de(&["puller", "electrico"]), None);
        assert_eq!(de(&[]), None);
    }

    #[test]
    fn tipo_por_contenido() {
        let (t, porque) =
            por_contenido(["PRESSE 07 - SCHÉMA ÉLECTRIQUE\nContacteur -KM3"]).unwrap();
        assert_eq!(t, Tipo::Electrico);
        assert!(porque.contains("«schema electrique» ×1"), "{porque}");
        let (t, _) = por_contenido(["Bomba 15 l/min, válvula 180 bar", "cilindro"]).unwrap();
        assert_eq!(t, Tipo::Hidraulico);
        let (t, porque) = por_contenido(["PRESSA 12 - SCHEMA IDRAULICO\nPompa, valvola"]).unwrap();
        assert_eq!(t, Tipo::Hidraulico);
        assert!(porque.contains("«schema idraulico» ×1"), "{porque}");
        let (t, _) = por_contenido(["Schema elettrico: contattore -KM3"]).unwrap();
        assert_eq!(t, Tipo::Electrico);
        let (t, _) = por_contenido(["Manuale d'uso e manutenzione"]).unwrap();
        assert_eq!(t, Tipo::Manual);
        // Muy poco o muy igualado: sin tipo
        assert_eq!(por_contenido(["contactor"]), None);
        assert_eq!(por_contenido(["contactor relé bomba válvula"]), None);
        assert_eq!(por_contenido([""]), None);
    }
}
