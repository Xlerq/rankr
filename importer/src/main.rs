use std::{env, io, path::PathBuf};

#[tokio::main]
async fn main() -> io::Result<()> {
    let offline = env::args_os().nth(1).is_some_and(|arg| arg == "--offline");
    let directory = archive_directory(
        env::var_os("RANKR_DATA_DIR").map(PathBuf::from),
        env::var_os("XDG_DATA_HOME").map(PathBuf::from),
        env::var_os("HOME").map(PathBuf::from),
    )?;
    if !offline {
        eprintln!("Refreshing WIG20 data in {}", directory.display());
        if let Err(error) = rankr::data_refresh::refresh(&directory).await {
            eprintln!("Refresh error: {error:#}");
        }
    }
    rankr::page::serve(directory, offline).await
}

fn archive_directory(
    override_dir: Option<PathBuf>,
    xdg_data_home: Option<PathBuf>,
    home: Option<PathBuf>,
) -> io::Result<PathBuf> {
    if let Some(directory) = override_dir {
        return if directory.is_absolute() {
            Ok(directory)
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "RANKR_DATA_DIR must be an absolute path",
            ))
        };
    }

    let data_home = xdg_data_home
        .filter(|path| path.is_absolute())
        .or_else(|| {
            home.filter(|path| path.is_absolute())
                .map(|path| path.join(".local").join("share"))
        })
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "cannot locate the archive; set RANKR_DATA_DIR to an absolute path",
            )
        })?;
    Ok(data_home.join("rankr"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_location_uses_absolute_paths_in_override_xdg_home_order() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let custom = root.join("custom");
        let xdg = root.join("xdg");
        let home = root.join("home");
        assert_eq!(
            archive_directory(Some(custom.clone()), Some(xdg.clone()), Some(home.clone())).unwrap(),
            custom
        );
        assert_eq!(
            archive_directory(None, Some(xdg.clone()), Some(home.clone())).unwrap(),
            xdg.join("rankr")
        );
        assert_eq!(
            archive_directory(None, Some("relative".into()), Some(home.clone())).unwrap(),
            home.join(".local").join("share").join("rankr")
        );
        assert!(archive_directory(Some("relative".into()), Some(xdg), Some(home)).is_err());
        assert!(archive_directory(None, None, None).is_err());
    }
}
