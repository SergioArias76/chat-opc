//! Vacaciones: el programa de Recursos Humanos de la OPC (legajos, licencias,
//! artículo 125, salidas particulares y tardanzas), dentro de OPC.
//!
//! Una PC "principal" guarda la base y es la única que escribe; las demás le
//! piden lo que necesitan por el canal cifrado de OPC. Ver `red.rs`.

pub mod api;
pub mod claves;
pub mod cuentas;
pub mod db;
mod demo;
pub mod dominio;
pub mod impresos;
mod metricas;
pub mod pantalla;
mod pdf;
pub mod red;
pub mod reportes;
