use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use crate::packaging;

const USER_AGENT: &str = "umsobeumdesce/0.1 (+https://github.com)";

pub enum DownloadEvent {
    Status(String),
    Downloaded { path: PathBuf, is_zip: bool },
    Error(String),
}

/// Downloads a file from `url` into `dest_dir`, then reports whether it looks like a zip.
/// Meant to be run on a background thread.
pub fn download_file(url: &str, dest_dir: &Path, tx: Sender<DownloadEvent>) {
    let _ = tx.send(DownloadEvent::Status("Baixando...".into()));

    let client = match reqwest::blocking::Client::builder().user_agent(USER_AGENT).build() {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(DownloadEvent::Error(format!("Falha ao criar cliente HTTP: {e}")));
            return;
        }
    };

    let response = match client.get(url).send() {
        Ok(r) => r,
        Err(e) => {
            let _ = tx.send(DownloadEvent::Error(format!("Falha na requisição: {e}")));
            return;
        }
    };

    if !response.status().is_success() {
        let status = response.status();
        let _ = tx.send(DownloadEvent::Error(format!("Servidor retornou {status}")));
        return;
    }

    let file_name = file_name_from_response(&response, url);

    let bytes = match response.bytes() {
        Ok(b) => b,
        Err(e) => {
            let _ = tx.send(DownloadEvent::Error(format!("Falha ao ler conteúdo: {e}")));
            return;
        }
    };

    if let Err(e) = std::fs::create_dir_all(dest_dir) {
        let _ = tx.send(DownloadEvent::Error(format!("Falha ao criar pasta de destino: {e}")));
        return;
    }

    let dest_path = unique_path(dest_dir, &file_name);
    if let Err(e) = std::fs::write(&dest_path, &bytes) {
        let _ = tx.send(DownloadEvent::Error(format!("Falha ao salvar arquivo: {e}")));
        return;
    }

    let is_zip = dest_path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        || packaging::looks_like_zip(&dest_path).unwrap_or(false);

    let _ = tx.send(DownloadEvent::Downloaded { path: dest_path, is_zip });
}

fn file_name_from_response(response: &reqwest::blocking::Response, url: &str) -> String {
    if let Some(cd) = response.headers().get(reqwest::header::CONTENT_DISPOSITION) {
        if let Ok(cd) = cd.to_str() {
            if let Some(name) = cd.split("filename=").nth(1) {
                return name.trim_matches('"').to_string();
            }
        }
    }
    url.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or("arquivo_baixado").to_string()
}

fn unique_path(dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }

    let path = Path::new(file_name);
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = path.extension().map(|e| e.to_string_lossy().to_string());

    for i in 1.. {
        let name = match &ext {
            Some(ext) => format!("{stem} ({i}).{ext}"),
            None => format!("{stem} ({i})"),
        };
        let candidate = dir.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!()
}
