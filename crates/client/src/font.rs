//! One app preference shared by the desktop CLI and Slint. No terminal files here.
use anyhow::Result;
use std::{fs, io::ErrorKind, path::Path};

pub fn cousine(data: &Path, choice: Option<bool>) -> Result<bool> {
    let marker = data.join("cousine.enabled");
    match choice {
        Some(true) => {
            fs::create_dir_all(data)?;
            if !marker.try_exists()? {
                fs::File::create_new(&marker)?;
            }
        }
        Some(false) => match fs::remove_file(&marker) {
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            result => result?,
        },
        None => {}
    }
    Ok(marker.try_exists()?)
}
