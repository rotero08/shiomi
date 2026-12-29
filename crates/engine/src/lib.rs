//! What ShioCore's engines for Linux and for Windows have in common: everything that only thinks. Where pictures come from,
//! what the mouse says and how a window is shown is different on each system and has no place here.
pub mod answers;
pub mod bars;
pub mod dots;
pub mod eye;
pub mod frame;
pub mod orders;
pub mod rhythm;
pub mod work;

use std::{sync::OnceLock, time::Instant};

/// One line in the log, with the seconds since the start.
#[macro_export]
macro_rules! say {
    ($($text:tt)*) => {{
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "[{:9.3}] {}", $crate::since(), format_args!($($text)*));
    }};
}

/// `SHIOCORE_TALK=1` writes every event of the mouse into the log, to find faults. Keys are never written down.
pub fn chatty() -> bool {
    static CHATTY: OnceLock<bool> = OnceLock::new();
    *CHATTY.get_or_init(|| std::env::var_os("SHIOCORE_TALK").is_some())
}

/// Seconds since the start.
pub fn since() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}
