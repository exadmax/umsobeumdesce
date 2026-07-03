use std::path::Path;
use std::sync::mpsc::Sender;

const UPLOAD_URL: &str = "https://0x0.st";
const USER_AGENT: &str = "umsobeumdesce/0.1 (+https://github.com)";

pub enum UploadEvent {
    Status(String),
    Done(String),
    Error(String),
}

/// Uploads a file to 0x0.st and reports progress/result through `tx`.
/// Meant to be run on a background thread.
pub fn upload_file(path: &Path, tx: Sender<UploadEvent>) {
    let _ = tx.send(UploadEvent::Status("Lendo arquivo...".into()));

    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            let _ = tx.send(UploadEvent::Error(format!("Falha ao ler arquivo: {e}")));
            return;
        }
    };

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "arquivo".to_string());

    let _ = tx.send(UploadEvent::Status("Enviando...".into()));

    let client = match reqwest::blocking::Client::builder().user_agent(USER_AGENT).build() {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(UploadEvent::Error(format!("Falha ao criar cliente HTTP: {e}")));
            return;
        }
    };

    let part = reqwest::blocking::multipart::Part::bytes(bytes).file_name(file_name);
    let form = reqwest::blocking::multipart::Form::new().part("file", part);

    let response = match client.post(UPLOAD_URL).multipart(form).send() {
        Ok(r) => r,
        Err(e) => {
            let _ = tx.send(UploadEvent::Error(format!("Falha na requisição: {e}")));
            return;
        }
    };

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().unwrap_or_default();
        let _ = tx.send(UploadEvent::Error(format!("Servidor retornou {status}: {body}")));
        return;
    }

    match response.text() {
        Ok(text) => {
            let url = text.trim().to_string();
            let _ = tx.send(UploadEvent::Done(url));
        }
        Err(e) => {
            let _ = tx.send(UploadEvent::Error(format!("Falha ao ler resposta: {e}")));
        }
    }
}
