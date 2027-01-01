//! Qué trae cada versión: se muestra una vez, en una ventana, después de actualizar.
//!
//! Al publicar una versión nueva, agregá su entrada ARRIBA de todo.

pub struct Version {
    pub version: &'static str,
    pub items: &'static [(&'static str, &'static str)],
}

pub const NOVEDADES: &[Version] = &[
    Version {
        version: "0.9.0",
        items: &[
            ("✨", "OPC ahora es el pack de programas de la oficina: arriba a la izquierda elegís entre Chat y Control de personal."),
            ("👥", "Control de personal: tu legajo, tus licencias, las horas de salida del mes, el artículo 125 y tus días de vacaciones, siempre a mano."),
            ("🖨", "Las solicitudes salen impresas en los formularios oficiales, ya completados con lo que cargaste."),
            ("✓", "La base vive en una PC principal y otras guardan copia: si la principal no está, otra toma el relevo sola."),
        ],
    },
    Version {
        version: "0.8.2",
        items: &[
            ("✓", "Arreglado: al abrir «Recordarme» un mensaje, el chat ya no se cierra cuando una de las opciones cae miércoles o sábado."),
            ("✓", "Arreglado: al completar una @mención con Tab, ahora podés seguir escribiendo."),
            ("✓", "Las opciones de una encuesta que mandaste vos ahora se leen bien sobre tu burbuja celeste."),
        ],
    },
    Version {
        version: "0.8.1",
        items: &[(
            "✓",
            "Arreglado: en un mensaje largo, las flechas ↑ y ↓ ahora mueven el texto junto con el cursor (antes solo andaba la ruedita del mouse).",
        )],
    },
    Version {
        version: "0.8.0",
        items: &[
            ("✨", "Estrenamos marca: el chat ahora se llama OPC, con logo, colores y letra nuevos. Tus mensajes van en celeste."),
            ("🙂", "Emojis a color en los mensajes, las reacciones y la lista de chats. Un mensaje que es solo emojis se ve grande."),
            ("✓", "Más emojis para elegir, ordenados por caras, gestos, oficina y símbolos."),
        ],
    },
    Version {
        version: "0.7.0",
        items: &[
            ("👥", "Cada chat de la lista muestra el último mensaje y la hora, así sabés de un vistazo dónde hay algo nuevo."),
            ("+", "La caja de escribir está más limpia: con el botón + adjuntás archivos, creás encuestas, programás mensajes o mandás un aviso urgente."),
            ("⋯", "Los ajustes de cada canal o grupo ahora están en el botón ⋯ de arriba."),
        ],
    },
    Version {
        version: "0.6.2",
        items: &[("✨", "Barra de la ventana renovada: oscura y del mismo color que el chat, más limpia y moderna.")],
    },
    Version {
        version: "0.6.1",
        items: &[(
            "✓",
            "Arreglado: el chat se quedaba tildado al abrir una conversación con un archivo que todavía no habías descargado.",
        )],
    },
    Version {
        version: "0.6.0",
        items: &[
            ("⚠", "Avisos urgentes: con el botón ⚠ al escribir, el mensaje le aparece en pantalla a cada uno hasta que toque «Leído». Debajo ves quién lo leyó y quién falta."),
            ("🙂", "Botón de emojis al lado de GIF para sumarlos a tus mensajes."),
            ("🔕", "Silenciá un canal o grupo con la campanita de arriba (o clic derecho en la lista). Si te mencionan, igual te avisa."),
            ("✏", "Estado con texto: «Vuelvo 15 hs», «En comisión»… Se pone en Tu perfil y tus compañeros lo ven al pasar el mouse por tu nombre."),
        ],
    },
    Version {
        version: "0.5.1",
        items: &[
            ("🖼", "Foto de perfil: tocá tu nombre abajo a la izquierda y elegí «Subir una foto». Tus compañeros la ven al lado de tus mensajes."),
            ("✏", "Desde ahí mismo cambiás tu nombre y tu estado."),
            ("✨", "Diseño renovado: íconos nuevos, interruptores y mensajes más prolijos."),
            ("🔔", "Después de cada actualización vas a ver acá las novedades."),
        ],
    },
    Version {
        version: "0.5.0",
        items: &[
            ("👥", "Grupos privados: armá uno con el + de GRUPOS. Solo sus integrantes ven los mensajes."),
            ("GIF", "Botón GIF para buscar y mandar GIFs animados."),
            ("🗑", "Los administradores pueden eliminar canales desde los ajustes del canal."),
            ("🪟", "Si el chat ya estaba abierto en la bandeja, abrirlo de nuevo muestra esa misma ventana."),
        ],
    },
    Version {
        version: "0.4.1",
        items: &[("🖼", "El programa tiene su propio ícono.")],
    },
];

/// Compara versiones "a.b.c" (lo que no se entiende cuenta como 0).
fn parse(v: &str) -> (u32, u32, u32) {
    let mut it = v.trim().split('.').map(|p| p.parse().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
}

/// Versiones posteriores a `seen` hasta la actual, de la más nueva a la más vieja.
pub fn since(seen: &str, current: &str) -> Vec<&'static Version> {
    let (seen, current) = (parse(seen), parse(current));
    NOVEDADES.iter().filter(|v| parse(v.version) > seen && parse(v.version) <= current).take(3).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muestra_solo_lo_nuevo() {
        let v: Vec<&str> = since("0.4.1", "0.5.1").iter().map(|v| v.version).collect();
        assert_eq!(v, vec!["0.5.1", "0.5.0"]);
        assert!(since("0.5.1", "0.5.1").is_empty());
        assert_eq!(NOVEDADES[0].version, env!("CARGO_PKG_VERSION"), "falta la entrada de novedades de esta versión");
    }
}
