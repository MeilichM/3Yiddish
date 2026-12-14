#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "windows")]
fn fallback_font() -> anyhow::Result<Option<tempfile::TempPath>> {
    use std::{env, io::Write, path::PathBuf};
    let Some(windows) = env::var_os("WINDIR") else {
        return Ok(None);
    };
    let fonts = PathBuf::from(windows).join("Fonts");
    if fonts.join("segoeui.ttf").is_file()
        || fonts.join("arial.ttf").is_file()
        || env::var_os("SLINT_DEFAULT_FONT").is_some_and(|path| PathBuf::from(path).is_file())
    {
        return Ok(None);
    }

    // Slint needs a default face before it registers the window's custom fonts.
    // Supply the bundled face only to this process on minimal Windows images.
    let mut file = tempfile::Builder::new().suffix(".ttf").tempfile()?;
    file.write_all(include_bytes!("../ui/fonts/Cousine-Regular.ttf"))?;
    let path = file.into_temp_path();
    // SAFETY: Windows only, at startup before creating Slint or worker threads.
    unsafe { env::set_var("SLINT_DEFAULT_FONT", &path) };
    Ok(Some(path))
}

fn main() -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    let _font = fallback_font()?;
    yiddish::run()
}
