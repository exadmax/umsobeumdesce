use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;

/// Zips an entire folder, preserving the folder name as the root entry inside the zip.
pub fn zip_folder(folder: &Path, output_zip: &Path) -> io::Result<()> {
    let folder_name = folder
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "pasta".to_string());

    let file = File::create(output_zip)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    for entry in walkdir::WalkDir::new(folder).into_iter().filter_map(|e| e.ok()) {
        let path = entry.path();
        let relative = path.strip_prefix(folder).unwrap();
        let entry_name = format!("{}/{}", folder_name, relative.to_string_lossy().replace('\\', "/"));

        if path.is_dir() {
            if !relative.as_os_str().is_empty() {
                zip.add_directory(format!("{entry_name}/"), options)?;
            }
        } else {
            zip.start_file(entry_name, options)?;
            let mut f = File::open(path)?;
            let mut buf = Vec::new();
            f.read_to_end(&mut buf)?;
            zip.write_all(&buf)?;
        }
    }

    zip.finish()?;
    Ok(())
}

/// Zips a flat list of individual files (no directory structure preserved).
pub fn zip_files(files: &[PathBuf], output_zip: &Path) -> io::Result<()> {
    let file = File::create(output_zip)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let mut used_names = std::collections::HashSet::new();

    for path in files {
        let base_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "arquivo".to_string());

        let mut entry_name = base_name.clone();
        let mut counter = 1;
        while used_names.contains(&entry_name) {
            let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let ext = path.extension().map(|e| e.to_string_lossy().to_string());
            entry_name = match &ext {
                Some(ext) => format!("{stem}_{counter}.{ext}"),
                None => format!("{stem}_{counter}"),
            };
            counter += 1;
        }
        used_names.insert(entry_name.clone());

        zip.start_file(entry_name, options)?;
        let mut f = File::open(path)?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        zip.write_all(&buf)?;
    }

    zip.finish()?;
    Ok(())
}

/// Extracts a zip archive into the destination folder, recreating the directory structure.
pub fn extract_zip(zip_path: &Path, dest_dir: &Path) -> io::Result<()> {
    let file = File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file).map_err(io::Error::other)?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(io::Error::other)?;
        let out_path = match entry.enclosed_name() {
            Some(name) => dest_dir.join(name),
            None => continue,
        };

        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out_file = File::create(&out_path)?;
            io::copy(&mut entry, &mut out_file)?;
        }
    }

    Ok(())
}

/// Checks the zip magic bytes ("PK\x03\x04") at the start of the file.
pub fn looks_like_zip(path: &Path) -> io::Result<bool> {
    let mut f = File::open(path)?;
    let mut magic = [0u8; 4];
    match f.read_exact(&mut magic) {
        Ok(()) => Ok(magic == [0x50, 0x4B, 0x03, 0x04]),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
        Err(e) => Err(e),
    }
}
