//! Compressing items into a `.zip`.

use std::fs::{self, File, Metadata};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use crate::transfer::{Control, Stop, free_path, measure};

/// Bytes compressed between two looks at cancel and pause.
const CHUNK: usize = 256 * 1024;

/// Compresses `sources` into a new archive called `name` (without `.zip`) in `folder`, and returns
/// it, or `None` when it was cancelled. Nothing is left behind unless it is whole.
pub fn compress(
    sources: &[PathBuf],
    folder: &Path,
    name: &str,
    control: &Control,
) -> io::Result<Option<PathBuf>> {
    for source in sources {
        let (bytes, files) = measure(source, control);
        control.expect(bytes, files);
    }
    let archive = free_path(&folder.join(format!("{name}.zip")), false);
    // In the same folder, so the last step is only a rename.
    // With a dot, as the partial copies: it stays hidden while it grows.
    let partial = free_path(&folder.join(format!(".{name}.zip.horreo-part")), false);
    let result = write(sources, &partial, control)
        .and_then(|()| fs::rename(&partial, &archive).map_err(Stop::from));
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    match result {
        Ok(()) => Ok(Some(archive)),
        Err(Stop::Cancelled) => Ok(None),
        Err(Stop::Failed(error)) => Err(error),
    }
}

fn write(sources: &[PathBuf], target: &Path, control: &Control) -> Result<(), Stop> {
    let file = File::options().write(true).create_new(true).open(target)?;
    let mut archive = ZipWriter::new(BufWriter::new(file));
    for source in sources {
        let name = horreo_core::crumbs::name_of(source);
        add(&mut archive, source, &name, control)?;
    }
    let mut file = archive.finish().map_err(io::Error::from)?;
    file.flush()?;
    Ok(())
}

/// Adds an item under `name`, and what a folder holds under it.
fn add(
    archive: &mut ZipWriter<BufWriter<File>>,
    path: &Path,
    name: &str,
    control: &Control,
) -> Result<(), Stop> {
    control.checkpoint()?;
    let metadata = fs::symlink_metadata(path)?;
    let options = options(&metadata);
    if metadata.is_dir() {
        archive
            .add_directory(name, options)
            .map_err(io::Error::from)?;
        let mut items: Vec<_> = fs::read_dir(path)?.collect::<Result<_, _>>()?;
        items.sort_by_key(fs::DirEntry::file_name);
        for item in items {
            let inside = format!("{name}/{}", item.file_name().to_string_lossy());
            add(archive, &item.path(), &inside, control)?;
        }
        return Ok(());
    }
    if metadata.is_symlink() {
        let target = fs::read_link(path)?;
        archive
            .add_symlink(name, target.to_string_lossy(), options)
            .map_err(io::Error::from)?;
        control.advance(0, 1);
        return Ok(());
    }
    // A socket or a device has nothing to compress, and reading it could wait forever.
    if !metadata.is_file() {
        return Err(io::Error::other(format!("{name} is not a file")).into());
    }
    let mut file = File::open(path)?;
    archive.start_file(name, options).map_err(io::Error::from)?;
    let mut buffer = vec![0; CHUNK];
    loop {
        control.checkpoint()?;
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        archive.write_all(&buffer[..read])?;
        control.advance(read as u64, 0);
    }
    control.advance(0, 1);
    Ok(())
}

fn options(metadata: &Metadata) -> SimpleFileOptions {
    let mut options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        // A file over 4 GB needs the larger format from its first byte.
        .large_file(metadata.len() >= u64::from(u32::MAX));
    let modified = metadata
        .modified()
        .ok()
        .map(|time| chrono::DateTime::<chrono::Local>::from(time).naive_local())
        // The format has no dates before 1980.
        .and_then(|time| DateTime::try_from(time).ok());
    if let Some(modified) = modified {
        options = options.last_modified_time(modified);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        options = options.unix_permissions(metadata.permissions().mode());
    }
    options
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_folder_goes_in_with_all_it_holds() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Trip");
        fs::create_dir_all(folder.join("empty")).unwrap();
        fs::write(folder.join("ñandú.txt"), "hello").unwrap();
        let control = Control::default();
        let archive = compress(std::slice::from_ref(&folder), dir.path(), "Trip", &control)
            .unwrap()
            .unwrap();
        assert!(archive.ends_with("Trip.zip"));
        let mut zip = zip::ZipArchive::new(File::open(&archive).unwrap()).unwrap();
        let mut names: Vec<String> = zip
            .file_names()
            .map(|name| name.unwrap().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["Trip/", "Trip/empty/", "Trip/ñandú.txt"]);
        let text = io::read_to_string(zip.by_name("Trip/ñandú.txt").unwrap()).unwrap();
        assert_eq!(text, "hello");
        assert_eq!(control.bytes(), (5, 5));
        // A second one takes a free name.
        let second = compress(&[folder], dir.path(), "Trip", &Control::default());
        assert!(second.unwrap().unwrap().ends_with("Trip (2).zip"));
    }

    #[test]
    fn a_cancelled_archive_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        fs::write(&file, "hello").unwrap();
        let control = Control::default();
        control.cancel();
        assert_eq!(compress(&[file], dir.path(), "a", &control).unwrap(), None);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
