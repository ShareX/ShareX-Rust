//! ShareX's uploaders (`ShareX.UploadersLib`): the uploader settings (`UploadersConfig.json`), custom uploaders
//! (`.sxcu`), the built-in image, text and file uploaders and URL shorteners, and the HTTP layer they share.
//!
//! Uploads block; run them on a background thread. Progress and cancellation go through [`Job`].

pub mod config;
pub mod custom;
pub mod http;
pub mod result;
pub mod services;
pub mod url;

pub use config::UploadersConfig;
pub use custom::{CustomUploaderDestinationType, CustomUploaderItem, Interaction, NoInteraction};
pub use http::{Job, Progress, ProxySettings};
pub use result::UploadResult;

use sharex_core::destinations::{FILE_DESTINATIONS, IMAGE_DESTINATIONS, TEXT_DESTINATIONS, URL_SHORTENERS};
use std::sync::Arc;

/// Where to upload, from the task settings.
#[derive(Clone, Debug)]
pub struct Destinations {
    pub image: String,
    pub image_file: String,
    pub text: String,
    pub text_file: String,
    pub file: String,
    pub url_shortener: String,
}

/// What is uploaded (`EDataType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataKind {
    Image,
    Text,
    File,
}

/// The display name of the uploader that handles a kind of data (`ServiceName`), for errors and history.
pub fn host_name(destinations: &Destinations, kind: DataKind) -> String {
    match kind {
        DataKind::Image if destinations.image != "FileUploader" => IMAGE_DESTINATIONS.describe(&destinations.image).into(),
        DataKind::Image => FILE_DESTINATIONS.describe(&destinations.image_file).into(),
        DataKind::Text if destinations.text != "FileUploader" => TEXT_DESTINATIONS.describe(&destinations.text).into(),
        DataKind::Text => FILE_DESTINATIONS.describe(&destinations.text_file).into(),
        DataKind::File => FILE_DESTINATIONS.describe(&destinations.file).into(),
    }
}

pub fn shortener_name(destinations: &Destinations) -> String {
    URL_SHORTENERS.describe(&destinations.url_shortener).into()
}

fn not_available(name: &str) -> UploadResult {
    UploadResult::error(format!("{name}: this uploader is not available in this version yet."))
}

/// Uploads with a file uploader (`FileDestination`).
pub fn upload_file_to(job: &Job, config: &UploadersConfig, destination: &str, data: Arc<[u8]>, file_name: &str, interaction: &Arc<dyn Interaction>) -> UploadResult {
    match destination {
        "Pomf" => services::pomf(job, config, data, file_name),
        "Uguu" => services::uguu(job, data, file_name),
        "SharedFolder" => {
            let account = usize::try_from(config.localhost_selected_files).ok().and_then(|i| config.localhost_account_list.get(i));
            services::shared_folder(job, account, &data, file_name)
        }
        "CustomFileUploader" => services::custom(job, config, CustomUploaderDestinationType::FileUploader, config.custom_file_uploader_selected, Some(data), file_name, "", interaction),
        other => not_available(FILE_DESTINATIONS.describe(other)),
    }
}

/// Uploads data of a kind with the destinations of the task (`WorkerTask.UploadImage`, `UploadText`, `UploadFile`).
pub fn upload(job: &Job, config: &UploadersConfig, destinations: &Destinations, kind: DataKind, data: Arc<[u8]>, file_name: &str, interaction: &Arc<dyn Interaction>) -> UploadResult {
    let mut result = match kind {
        DataKind::Image => match destinations.image.as_str() {
            "Imgur" => services::imgur(job, config, data, file_name),
            "CustomImageUploader" => {
                services::custom(job, config, CustomUploaderDestinationType::ImageUploader, config.custom_image_uploader_selected, Some(data), file_name, "", interaction)
            }
            "FileUploader" => upload_file_to(job, config, &destinations.image_file, data, file_name, interaction),
            other => not_available(IMAGE_DESTINATIONS.describe(other)),
        },
        DataKind::Text => {
            let text = String::from_utf8_lossy(&data).into_owned();
            match destinations.text.as_str() {
                "Hastebin" => services::hastebin(job, config, &text, file_name),
                "CustomTextUploader" => {
                    services::custom(job, config, CustomUploaderDestinationType::TextUploader, config.custom_text_uploader_selected, Some(data), file_name, &text, interaction)
                }
                "FileUploader" => upload_file_to(job, config, &destinations.text_file, data, file_name, interaction),
                other => not_available(TEXT_DESTINATIONS.describe(other)),
            }
        }
        DataKind::File => upload_file_to(job, config, &destinations.file, data, file_name, interaction),
    };
    if !result.errors.is_empty() {
        let title = sharex_l10n::tr(sharex_l10n::main::WorkerTask_ErrorTitle).replace("{0}", &host_name(destinations, kind));
        if !title.is_empty() && !result.errors.iter().any(|e| e.starts_with(&title)) {
            result.errors.insert(0, title);
        }
    }
    result
}

/// Shortens a URL with the task's URL shortener (`WorkerTask.ShortenURL`).
pub fn shorten_url(job: &Job, config: &UploadersConfig, destinations: &Destinations, url: &str, interaction: &Arc<dyn Interaction>) -> UploadResult {
    services::shorten(job, config, &destinations.url_shortener, url, interaction)
}
