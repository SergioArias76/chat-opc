//! Datos de ejemplo, con personas inventadas, para probar y mostrar Vacaciones.
//! Solo se usan en perfiles de prueba (`CHATOPC_PERFIL` + `CHATOPC_VAC_DEMO`).

use super::cuentas;
use super::dominio::{self as d, Obj, R};
use rusqlite::Connection;
use serde_json::{json, Value};

fn obj(v: Value) -> Obj {
    serde_json::from_value(v).unwrap_or_default()
}

fn persona(apellido: &str, nombre: &str, dni: &str, cargo: &str, area: &str) -> Obj {
    obj(json!({
        "apellido": apellido, "nombre": nombre, "dni": dni, "nacimiento": "1987-04-12",
        "ingreso_ap": "2012-03-01", "ingreso_opc": "2016-08-01", "cargo": cargo, "funcion": "Gestión de contrataciones",
        "area": area, "correo": format!("{}@example.invalid", nombre.to_lowercase()), "telefono": "", "observaciones": ""
    }))
}

pub fn sembrar(c: &Connection) -> R<()> {
    let it = 1000;
    let admin = cuentas::alta_con(
        c,
        "admin.demo",
        "Oficina-Demo-Admin!27",
        true,
        &persona("Ríos", "Carolina", "99000101", "Jefa de Departamento", "Recursos Humanos"),
        "admin.demo",
        it,
    )?;
    let tomas = cuentas::alta_con(
        c,
        "agente.demo",
        "Oficina-Demo-Agente!27",
        false,
        &persona("Benítez", "Tomás", "99000102", "Analista", "Compras y Licitaciones"),
        "admin.demo",
        it,
    )?;
    let lucia = cuentas::alta_con(
        c,
        "agente.otro",
        "Oficina-Demo-Otro!27",
        false,
        &persona("Quiroga", "Lucía", "99000103", "Administrativa", "Mesa de Entradas"),
        "admin.demo",
        it,
    )?;
    let javier = cuentas::alta_con(
        c,
        "javier.medina",
        "Oficina-Demo-Javier!27",
        false,
        &persona("Medina", "Javier", "99000104", "Asesor Legal", "Asuntos Jurídicos"),
        "admin.demo",
        it,
    )?;
    let _ = admin;
    let a = "admin.demo";
    let año = d::hoy().format("%Y").to_string();
    let y: i32 = año.parse().unwrap_or(2026);
    let f = |m: u32, dia: u32| format!("{y}-{m:02}-{dia:02}");
    let mes = d::hoy().format("%m").to_string().parse::<u32>().unwrap_or(12);
    for (p, n) in [(tomas, 20), (lucia, 15), (javier, 25)] {
        d::cambiar_cupo(c, p, "vacaciones", y, n, a, "Carga inicial según antigüedad")?;
    }
    // Tomás: vacaciones concedidas y una salida validada.
    let t = d::crear_tramite(
        c,
        tomas,
        "vacaciones",
        &f(2, 9),
        &f(2, 13),
        Some(y as i64),
        "",
        obj(json!({"dias": 5, "periodo": "1° período", "fecha_peticion": f(1, 20)})),
        "agente.demo",
    )?;
    d::aprobar_interno(c, &d::cargar_tramite(c, t)?, a, "Rawson", None, "9 años", "", None)?;
    d::resolver(c, &d::cargar_tramite(c, t)?, a, "concedida", "Dirección General", "", &f(2, 3), "48", &año)?;
    let s = d::crear_tramite(c, tomas, "salida", &f(mes, 3), "", None, "Trámite bancario", Obj::new(), "agente.demo")?;
    d::aprobar_interno(c, &d::cargar_tramite(c, s)?, a, "Rawson", None, "", "", None)?;
    d::validar_salida(c, &d::cargar_tramite(c, s)?, a, "10:00", "11:15", "Sí", "Mesa de Entradas")?;
    d::crear_tramite(
        c,
        tomas,
        "otra",
        &f(mes, 15),
        &f(mes, 16),
        None,
        "Licencia por examen",
        obj(json!({"dias": 2})),
        "agente.demo",
    )?;
    // Lucía: artículo 125 y una salida para atender.
    d::crear_tramite(
        c,
        lucia,
        "art125",
        &f(mes, 11),
        &f(mes, 11),
        None,
        "Atención de un familiar enfermo",
        obj(json!({"dias": 1, "modalidad": "justificada", "fecha_peticion": f(mes, 10)})),
        "agente.otro",
    )?;
    let s2 = d::crear_tramite(c, lucia, "salida", &f(mes, 12), "", None, "Turno médico", Obj::new(), "agente.otro")?;
    d::aprobar_interno(c, &d::cargar_tramite(c, s2)?, a, "Rawson", None, "", "", None)?;
    // Javier: una tardanza.
    d::crear_tramite(
        c,
        javier,
        "tardanza",
        &f(mes, 9),
        "",
        None,
        "Corte de ruta en el acceso",
        obj(json!({"retraso": 25, "destinatario": "Jefa de Departamento"})),
        "javier.medina",
    )?;
    Ok(())
}
