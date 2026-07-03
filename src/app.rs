use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

use crate::download::{self, DownloadEvent};
use crate::packaging;
use crate::upload::{self, Backend as UploadBackend, UploadEvent};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Tab {
    #[default]
    Enviar,
    Receber,
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum PackMode {
    #[default]
    SingleFile,
    MultipleFiles,
    Folder,
}

#[derive(Default)]
pub struct App {
    tab: Tab,

    // Enviar
    pack_mode: PackMode,
    upload_backend: UploadBackend,
    selected_paths: Vec<PathBuf>,
    upload_busy: bool,
    upload_status: String,
    upload_result_url: Option<String>,
    upload_error: Option<String>,
    upload_rx: Option<Receiver<UploadEvent>>,

    // Receber
    download_url_input: String,
    download_busy: bool,
    download_status: String,
    download_error: Option<String>,
    download_rx: Option<Receiver<DownloadEvent>>,
    downloaded_file: Option<PathBuf>,
    downloaded_is_zip: bool,
    extract_done_message: Option<String>,
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_upload();
        self.poll_download();

        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Enviar, "📤 Enviar");
                ui.selectable_value(&mut self.tab, Tab::Receber, "📥 Receber");
            });
            ui.add_space(4.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
            Tab::Enviar => self.ui_enviar(ui),
            Tab::Receber => self.ui_receber(ui),
        });

        if self.upload_busy || self.download_busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}

impl App {
    fn ui_enviar(&mut self, ui: &mut egui::Ui) {
        ui.heading("Enviar arquivo");
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.pack_mode, PackMode::SingleFile, "Arquivo único");
            ui.selectable_value(&mut self.pack_mode, PackMode::MultipleFiles, "Vários arquivos (zip)");
            ui.selectable_value(&mut self.pack_mode, PackMode::Folder, "Pasta (zip)");
        });

        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label("Serviço:");
            egui::ComboBox::from_id_salt("upload_backend")
                .selected_text(self.upload_backend.label())
                .show_ui(ui, |ui| {
                    for backend in UploadBackend::ALL {
                        ui.selectable_value(&mut self.upload_backend, backend, backend.label());
                    }
                });
        });

        ui.add_space(8.0);

        if ui.button("Selecionar...").clicked() {
            self.selected_paths.clear();
            self.upload_error = None;
            self.upload_result_url = None;
            match self.pack_mode {
                PackMode::SingleFile => {
                    if let Some(path) = rfd::FileDialog::new().pick_file() {
                        self.selected_paths.push(path);
                    }
                }
                PackMode::MultipleFiles => {
                    if let Some(paths) = rfd::FileDialog::new().pick_files() {
                        self.selected_paths = paths;
                    }
                }
                PackMode::Folder => {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        self.selected_paths.push(path);
                    }
                }
            }
        }

        if !self.selected_paths.is_empty() {
            ui.add_space(4.0);
            for p in &self.selected_paths {
                ui.label(p.display().to_string());
            }
        }

        ui.add_space(12.0);

        let can_send = !self.selected_paths.is_empty() && !self.upload_busy;
        if ui.add_enabled(can_send, egui::Button::new("Enviar")).clicked() {
            self.start_upload();
        }

        ui.add_space(12.0);

        if self.upload_busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(&self.upload_status);
            });
        }

        if let Some(url) = self.upload_result_url.clone() {
            ui.add_space(8.0);
            ui.label("Link para compartilhar:");
            ui.horizontal(|ui| {
                let mut display = url.clone();
                ui.add(egui::TextEdit::singleline(&mut display).desired_width(320.0));
                if ui.button("Copiar").clicked() {
                    self.copy_to_clipboard(&url);
                }
            });
        }

        if let Some(err) = &self.upload_error {
            ui.add_space(8.0);
            ui.colored_label(egui::Color32::RED, err);
        }
    }

    fn ui_receber(&mut self, ui: &mut egui::Ui) {
        ui.heading("Receber arquivo");
        ui.add_space(8.0);

        ui.label("Cole o link recebido:");
        ui.add(egui::TextEdit::singleline(&mut self.download_url_input).desired_width(400.0));

        ui.add_space(8.0);
        let can_download = !self.download_url_input.trim().is_empty() && !self.download_busy;
        if ui.add_enabled(can_download, egui::Button::new("Baixar")).clicked() {
            self.start_download();
        }

        ui.add_space(12.0);

        if self.download_busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(&self.download_status);
            });
        }

        if let Some(err) = &self.download_error {
            ui.colored_label(egui::Color32::RED, err);
        }

        if let Some(path) = self.downloaded_file.clone() {
            ui.add_space(8.0);
            ui.label(format!("Arquivo salvo em: {}", path.display()));

            if self.downloaded_is_zip && self.extract_done_message.is_none() {
                ui.horizontal(|ui| {
                    if ui.button("Descompactar...").clicked() {
                        if let Some(dest) = rfd::FileDialog::new().pick_folder() {
                            match packaging::extract_zip(&path, &dest) {
                                Ok(()) => {
                                    self.extract_done_message =
                                        Some(format!("Descompactado em: {}", dest.display()));
                                }
                                Err(e) => {
                                    self.download_error = Some(format!("Falha ao descompactar: {e}"));
                                }
                            }
                        }
                    }
                    if ui.button("Manter compactado").clicked() {
                        self.extract_done_message = Some("Mantido como .zip".into());
                    }
                });
            }

            if let Some(msg) = &self.extract_done_message {
                ui.add_space(4.0);
                ui.label(msg);
            }
        }
    }

    fn start_upload(&mut self) {
        self.upload_error = None;
        self.upload_result_url = None;
        self.upload_busy = true;
        self.upload_status = "Preparando...".into();

        let mode = self.pack_mode;
        let backend = self.upload_backend;
        let paths = self.selected_paths.clone();
        let (tx, rx) = channel();
        self.upload_rx = Some(rx);

        std::thread::spawn(move || match prepare_upload_path(mode, &paths, &tx) {
            Ok((file_path, _temp_guard)) => {
                upload::upload_file(&file_path, backend, tx);
            }
            Err(e) => {
                let _ = tx.send(UploadEvent::Error(e));
            }
        });
    }

    fn start_download(&mut self) {
        self.download_error = None;
        self.downloaded_file = None;
        self.extract_done_message = None;
        self.download_busy = true;
        self.download_status = "Preparando...".into();

        let url = self.download_url_input.trim().to_string();
        let dest_dir = downloads_dir();

        let (tx, rx) = channel();
        self.download_rx = Some(rx);

        std::thread::spawn(move || {
            download::download_file(&url, &dest_dir, tx);
        });
    }

    fn poll_upload(&mut self) {
        if let Some(rx) = self.upload_rx.take() {
            let mut finished = false;
            while let Ok(event) = rx.try_recv() {
                match event {
                    UploadEvent::Status(s) => self.upload_status = s,
                    UploadEvent::Done(url) => {
                        self.upload_result_url = Some(url);
                        self.upload_busy = false;
                        finished = true;
                    }
                    UploadEvent::Error(e) => {
                        self.upload_error = Some(e);
                        self.upload_busy = false;
                        finished = true;
                    }
                }
            }
            if !finished {
                self.upload_rx = Some(rx);
            }
        }
    }

    fn poll_download(&mut self) {
        if let Some(rx) = self.download_rx.take() {
            let mut finished = false;
            while let Ok(event) = rx.try_recv() {
                match event {
                    DownloadEvent::Status(s) => self.download_status = s,
                    DownloadEvent::Downloaded { path, is_zip } => {
                        self.downloaded_file = Some(path);
                        self.downloaded_is_zip = is_zip;
                        self.download_busy = false;
                        finished = true;
                    }
                    DownloadEvent::Error(e) => {
                        self.download_error = Some(e);
                        self.download_busy = false;
                        finished = true;
                    }
                }
            }
            if !finished {
                self.download_rx = Some(rx);
            }
        }
    }

    fn copy_to_clipboard(&self, text: &str) {
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            let _ = clipboard.set_text(text.to_string());
        }
    }
}

/// Resolves the file that should actually be uploaded, packaging it into a temporary
/// zip first when the mode requires it. The returned `TempPath` (if any) must be kept
/// alive until after the upload completes, since dropping it deletes the temp file.
fn prepare_upload_path(
    mode: PackMode,
    paths: &[PathBuf],
    tx: &Sender<UploadEvent>,
) -> Result<(PathBuf, Option<tempfile::TempPath>), String> {
    match mode {
        PackMode::SingleFile => {
            let path = paths
                .first()
                .cloned()
                .ok_or_else(|| "Nenhum arquivo selecionado".to_string())?;
            Ok((path, None))
        }
        PackMode::MultipleFiles => {
            let _ = tx.send(UploadEvent::Status("Compactando arquivos...".into()));
            let temp_path = new_temp_zip_path()?;
            packaging::zip_files(paths, &temp_path).map_err(|e| format!("Falha ao compactar: {e}"))?;
            Ok((temp_path.to_path_buf(), Some(temp_path)))
        }
        PackMode::Folder => {
            let _ = tx.send(UploadEvent::Status("Compactando pasta...".into()));
            let folder = paths.first().ok_or_else(|| "Nenhuma pasta selecionada".to_string())?;
            let temp_path = new_temp_zip_path()?;
            packaging::zip_folder(folder, &temp_path).map_err(|e| format!("Falha ao compactar: {e}"))?;
            Ok((temp_path.to_path_buf(), Some(temp_path)))
        }
    }
}

fn new_temp_zip_path() -> Result<tempfile::TempPath, String> {
    tempfile::Builder::new()
        .suffix(".zip")
        .tempfile()
        .map(|f| f.into_temp_path())
        .map_err(|e| format!("Falha ao criar arquivo temporário: {e}"))
}

fn downloads_dir() -> PathBuf {
    std::env::var("USERPROFILE")
        .map(|profile| PathBuf::from(profile).join("Downloads"))
        .unwrap_or_else(|_| std::env::temp_dir())
}
