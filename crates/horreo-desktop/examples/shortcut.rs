//! `cargo run -p horreo-desktop --example shortcut -- status|on|off`: tries the shortcut by itself,
//! for example inside an isolated KWin session.

fn main() -> Result<(), horreo_desktop::DesktopError> {
    match std::env::args().nth(1).as_deref() {
        Some("on") => horreo_desktop::shortcut::set(true)?,
        Some("off") => horreo_desktop::shortcut::set(false)?,
        _ => {}
    }
    println!("{:?}", horreo_desktop::shortcut::state());
    Ok(())
}
