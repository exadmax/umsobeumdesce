use std::path::Path;
use std::sync::mpsc::Sender;
use std::time::Duration;

use reqwest::blocking::{multipart, Client};

const USER_AGENT: &str = "umsobeumdesce/0.1 (+https://github.com)";

pub enum UploadEvent {
    Status(String),
    Done(String),
    Error(String),
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]
pub enum Backend {
    #[default]
    Auto,
    UploaderSh,
    Catbox,
    Litterbox,
    TransferSh,
}

impl Backend {
    pub const ALL: [Backend; 5] = [
        Backend::Auto,
        Backend::UploaderSh,
        Backend::Catbox,
        Backend::Litterbox,
        Backend::TransferSh,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Backend::Auto => "Automático (tenta vários)",
            Backend::UploaderSh => "uploader.sh",
            Backend::Catbox => "catbox.moe (permanente)",
            Backend::Litterbox => "litterbox.catbox.moe (72h)",
            Backend::TransferSh => "transfer.sh",
        }
    }

    /// Concrete backends tried, in order, when `Auto` is selected.
    const AUTO_ORDER: [Backend; 4] = [
        Backend::UploaderSh,
        Backend::Catbox,
        Backend::Litterbox,
        Backend::TransferSh,
    ];
}

/// Uploads a file using the selected backend (or tries several, in order, when `Backend::Auto`
/// is selected) and reports progress/result through `tx`. Meant to be run on a background thread.
pub fn upload_file(path: &Path, backend: Backend, tx: Sender<UploadEvent>) {
    let client = match build_client() {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(UploadEvent::Error(e));
            return;
        }
    };

    let candidates: Vec<Backend> = match backend {
        Backend::Auto => Backend::AUTO_ORDER.to_vec(),
        other => vec![other],
    };

    let mut last_error = String::new();
    for candidate in candidates {
        let _ = tx.send(UploadEvent::Status(format!("Enviando via {}...", candidate.label())));
        match try_upload(&client, candidate, path) {
            Ok(url) => {
                let _ = tx.send(UploadEvent::Done(url));
                return;
            }
            Err(e) => {
                last_error = format!("{}: {e}", candidate.label());
            }
        }
    }

    let _ = tx.send(UploadEvent::Error(format!(
        "Falha ao enviar arquivo. {last_error}"
    )));
}

fn build_client() -> Result<Client, String> {
    Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| format!("Falha ao criar cliente HTTP: {e}"))
}

fn try_upload(client: &Client, backend: Backend, path: &Path) -> Result<String, String> {
    match backend {
        Backend::UploaderSh => upload_uploader_sh(client, path),
        Backend::Catbox => upload_multipart(
            client,
            path,
            "https://catbox.moe/user/api.php",
            "fileToUpload",
            &[("reqtype", "fileupload")],
        ),
        Backend::Litterbox => upload_multipart(
            client,
            path,
            "https://litterbox.catbox.moe/resources/internals/api.php",
            "fileToUpload",
            &[("reqtype", "fileupload"), ("time", "72h")],
        ),
        Backend::TransferSh => upload_put(client, path),
        Backend::Auto => unreachable!("Auto is expanded into concrete backends before this point"),
    }
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "arquivo".to_string())
}

fn upload_multipart(
    client: &Client,
    path: &Path,
    url: &str,
    file_field: &str,
    extra_fields: &[(&str, &str)],
) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Falha ao ler arquivo: {e}"))?;
    let file_name = file_name_of(path);

    let mut form = multipart::Form::new();
    for (key, value) in extra_fields {
        form = form.text(key.to_string(), value.to_string());
    }
    let part = multipart::Part::bytes(bytes).file_name(file_name);
    form = form.part(file_field.to_string(), part);

    let response = client
        .post(url)
        .multipart(form)
        .send()
        .map_err(|e| format!("Falha na requisição: {e}"))?;

    finish_response(response)
}

fn upload_put(client: &Client, path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Falha ao ler arquivo: {e}"))?;
    let target = format!("https://transfer.sh/{}", file_name_of(path));

    let response = client
        .put(&target)
        .body(bytes)
        .send()
        .map_err(|e| format!("Falha na requisição: {e}"))?;

    finish_response(response)
}

fn upload_uploader_sh(client: &Client, path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("Falha ao ler arquivo: {e}"))?;
    let body = reqwest::blocking::Body::new(std::io::BufReader::new(file));

    let response = client
        .put("https://uploader.sh")
        .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
        .body(body)
        .send()
        .map_err(|e| format!("Falha na requisição: {e}"))?;

    finish_response(response)
}

fn finish_response(response: reqwest::blocking::Response) -> Result<String, String> {
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().unwrap_or_default();
        return Err(format!("servidor retornou {status}: {body}"));
    }

    let text = response.text().map_err(|e| format!("falha ao ler resposta: {e}"))?;
    let url = text.trim().to_string();
    if !url.starts_with("http") {
        return Err(format!("resposta inesperada: {url}"));
    }
    Ok(url)
}
