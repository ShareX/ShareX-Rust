//! Custom uploaders (`CustomUploaderItem`): `.sxcu` files and the `CustomUploadersList` of the uploaders config,
//! sending the configured request and parsing its response.

pub mod jsonpath;
pub mod syntax;
pub mod xpath;

use crate::http::{self, Body, Job, Method, Multipart, ResponseInfo};
use crate::result::UploadResult;
use crate::url;
use serde::{Deserialize, Serialize};
use sharex_core::{flags_enum, named_enum};
use sharex_l10n::{tr, uploaders as s};
use indexmap::IndexMap;
use std::sync::Arc;
pub use syntax::{EmailPromptResult, InstancePickerOption, InstancePickerPrompt, Interaction, NoInteraction, Parser};

flags_enum! {
    /// What a custom uploader can be used for (`CustomUploaderDestinationType`).
    pub struct CustomUploaderDestinationType {
        ImageUploader = 0,
        TextUploader = 1,
        FileUploader = 2,
        URLShortener = 3,
        URLSharingService = 4,
    }
}

named_enum! {
    pub enum CustomUploaderBody { None, MultipartFormData, FormURLEncoded, JSON, XML, Binary }
}

named_enum! {
    pub enum HttpMethod { GET, POST, PUT, PATCH, DELETE }
}

impl HttpMethod {
    fn method(self) -> Method {
        Method::parse(self.name())
    }
}

/// ShareX writes unset text as `null`; read it as an empty string.
fn null_str<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

fn is_empty_str(s: &str) -> bool {
    s.is_empty()
}

fn is_empty_map(m: &Option<IndexMap<String, String>>) -> bool {
    m.as_ref().is_none_or(|m| m.is_empty())
}

fn none_type(t: &CustomUploaderDestinationType) -> bool {
    t.is_empty()
}

fn none_body(b: &CustomUploaderBody) -> bool {
    *b == CustomUploaderBody::None
}

/// A custom uploader. Field order and names match ShareX's `.sxcu` files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct CustomUploaderItem {
    #[serde(skip_serializing_if = "is_empty_str", deserialize_with = "null_str")]
    pub version: String,
    #[serde(skip_serializing_if = "is_empty_str", deserialize_with = "null_str")]
    pub name: String,
    #[serde(skip_serializing_if = "none_type")]
    pub destination_type: CustomUploaderDestinationType,
    pub request_method: HttpMethod,
    #[serde(rename = "RequestURL", skip_serializing_if = "is_empty_str", deserialize_with = "null_str")]
    pub request_url: String,
    #[serde(skip_serializing_if = "is_empty_map")]
    pub parameters: Option<IndexMap<String, String>>,
    #[serde(skip_serializing_if = "is_empty_map")]
    pub headers: Option<IndexMap<String, String>>,
    #[serde(skip_serializing_if = "none_body")]
    pub body: CustomUploaderBody,
    #[serde(skip_serializing_if = "is_empty_map")]
    pub arguments: Option<IndexMap<String, String>>,
    #[serde(skip_serializing_if = "is_empty_str", deserialize_with = "null_str")]
    pub file_form_name: String,
    #[serde(skip_serializing_if = "is_empty_str", deserialize_with = "null_str")]
    pub data: String,
    #[serde(rename = "URL", skip_serializing_if = "is_empty_str", deserialize_with = "null_str")]
    pub url: String,
    #[serde(rename = "ThumbnailURL", skip_serializing_if = "is_empty_str", deserialize_with = "null_str")]
    pub thumbnail_url: String,
    #[serde(rename = "DeletionURL", skip_serializing_if = "is_empty_str", deserialize_with = "null_str")]
    pub deletion_url: String,
    #[serde(skip_serializing_if = "is_empty_str", deserialize_with = "null_str")]
    pub error_message: String,
}

impl Default for CustomUploaderItem {
    fn default() -> Self {
        Self {
            version: String::new(),
            name: String::new(),
            destination_type: CustomUploaderDestinationType::None,
            request_method: HttpMethod::POST,
            request_url: String::new(),
            parameters: None,
            headers: None,
            body: CustomUploaderBody::None,
            arguments: None,
            file_form_name: String::new(),
            data: String::new(),
            url: String::new(),
            thumbnail_url: String::new(),
            deletion_url: String::new(),
            error_message: String::new(),
        }
    }
}

/// Compares `a.b.c` versions.
fn compare_version(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |v: &str| v.split('.').map(|p| p.trim().parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    let (a, b) = (parse(a), parse(b));
    for i in 0..a.len().max(b.len()) {
        let o = a.get(i).unwrap_or(&0).cmp(b.get(i).unwrap_or(&0));
        if o.is_ne() {
            return o;
        }
    }
    std::cmp::Ordering::Equal
}

/// What the request is for: the file name and the text input (the text, or the URL to shorten).
pub struct Input<'a> {
    pub file_name: &'a str,
    pub input: &'a str,
}

impl CustomUploaderItem {
    /// A new uploader (`Init`).
    pub fn new() -> Self {
        Self { version: sharex_core::settings::SHAREX_VERSION.into(), body: CustomUploaderBody::MultipartFormData, ..Default::default() }
    }

    /// The name, or the host of the request URL (`ToString`).
    pub fn display_name(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        let host = url::host_name(&self.request_url);
        if host.is_empty() { "Name".into() } else { host }
    }

    pub fn file_name(&self) -> String {
        format!("{}.sxcu", self.display_name())
    }

    /// Reads a `.sxcu` file or text.
    pub fn from_json(text: &str) -> anyhow::Result<Self> {
        let mut item: Self = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
        item.check_backward_compatibility()?;
        Ok(item)
    }

    pub fn to_json(&self) -> String {
        let mut item = self.clone();
        // The name is left out when it is just the host (`ShouldSerializeName`).
        if item.name == url::host_name(&item.request_url) {
            item.name.clear();
        }
        if !matches!(item.body, CustomUploaderBody::MultipartFormData | CustomUploaderBody::FormURLEncoded) {
            item.arguments = None;
        }
        if item.body != CustomUploaderBody::MultipartFormData {
            item.file_form_name.clear();
        }
        if !matches!(item.body, CustomUploaderBody::JSON | CustomUploaderBody::XML) {
            item.data.clear();
        }
        serde_json::to_string_pretty(&item).unwrap_or_default()
    }

    fn parser(&self, input: &Input, interaction: &Arc<dyn Interaction>) -> Parser {
        Parser { file_name: input.file_name.into(), input: input.input.into(), interaction: interaction.clone(), ..Default::default() }
    }

    fn parse_map(&self, map: &Option<IndexMap<String, String>>, input: &Input, interaction: &Arc<dyn Interaction>) -> Result<Vec<(String, String)>, String> {
        let parser = Parser { use_name_parser: true, ..self.parser(input, interaction) };
        map.iter().flatten().map(|(k, v)| Ok((k.clone(), parser.parse(v)?))).collect()
    }

    /// `GetRequestURL`.
    pub fn request_url(&self, input: &Input, interaction: &Arc<dyn Interaction>) -> Result<String, String> {
        if self.request_url.is_empty() {
            return Err(tr(s::CustomUploaderItem_Request_URL_must_be_configured).into());
        }
        let parser = Parser { url_encode: true, ..self.parser(input, interaction) };
        let url = url::fix_prefix(&parser.parse(&self.request_url)?);
        Ok(url::with_query(&url, &self.parse_map(&self.parameters, input, interaction)?))
    }

    fn content_type(&self) -> Option<&'static str> {
        match self.body {
            CustomUploaderBody::MultipartFormData => Some("multipart/form-data"),
            CustomUploaderBody::FormURLEncoded => Some("application/x-www-form-urlencoded"),
            CustomUploaderBody::JSON => Some("application/json"),
            CustomUploaderBody::XML => Some("application/xml"),
            CustomUploaderBody::Binary => Some("application/octet-stream"),
            CustomUploaderBody::None => None,
        }
    }

    /// `GetData`: the JSON or XML body with `{input}` and `{filename}` encoded for it.
    fn body_data(&self, input: &Input) -> String {
        let mut parser = sharex_core::name_parser::NameParser::new(sharex_core::name_parser::NameParserType::Text);
        parser.allow_file_read = false;
        let encode = |v: &str| match self.body {
            CustomUploaderBody::JSON => url::json_encode(v),
            CustomUploaderBody::XML => url::xml_encode(v),
            _ => v.to_string(),
        };
        replace_ignore_case(&replace_ignore_case(&parser.parse(&self.data), "{input}", &encode(input.input)), "{filename}", &encode(input.file_name))
    }

    /// Sends the request: the file (multipart or binary), the text (form fields, JSON, XML) or nothing.
    pub fn send(&self, job: &Job, input: &Input, file: Option<Arc<[u8]>>, interaction: &Arc<dyn Interaction>, result: &mut UploadResult) -> Option<ResponseInfo> {
        let built = (|| -> Result<(String, Vec<(String, String)>, Body), String> {
            let url = self.request_url(input, interaction)?;
            let headers = self.parse_map(&self.headers, input, interaction)?;
            let body = match (self.body, &file) {
                (CustomUploaderBody::MultipartFormData, Some(data)) => {
                    if self.file_form_name.is_empty() {
                        return Err(tr(s::CustomUploaderItem_File_form_name_must_be_configured).into());
                    }
                    Body::Multipart(Multipart::new(self.parse_map(&self.arguments, input, interaction)?).file(&self.file_form_name, input.file_name, data.clone()))
                }
                (CustomUploaderBody::MultipartFormData, None) => Body::Multipart(Multipart::new(self.parse_map(&self.arguments, input, interaction)?)),
                (CustomUploaderBody::Binary, Some(data)) => Body::Stream { data: data.clone(), content_type: Some(http::mime_type(input.file_name)) },
                (CustomUploaderBody::FormURLEncoded, _) => {
                    let args = self.parse_map(&self.arguments, input, interaction)?;
                    Body::Bytes(url::query_string(&args, false).into_bytes(), self.content_type().map(str::to_string))
                }
                (CustomUploaderBody::JSON | CustomUploaderBody::XML, _) => Body::Bytes(self.body_data(input).into_bytes(), self.content_type().map(str::to_string)),
                (CustomUploaderBody::None, _) => Body::None,
                (body, _) => return Err(tr(s::CustomUploader_Unsupported_request_format).replace("{0}", body.name())),
            };
            Ok((url, headers, body))
        })();
        match built {
            Ok((url, headers, body)) => http::request(job, &mut result.errors, self.request_method.method(), &url, &headers, body),
            Err(e) => {
                result.errors.push(e);
                None
            }
        }
    }

    /// `ParseResponse`: the URLs from the response, or the error message.
    pub fn parse_response(&self, result: &mut UploadResult, response: &ResponseInfo, input: &Input, is_shortened_url: bool, interaction: &Arc<dyn Interaction>) {
        result.response = response.text.clone();
        result.response_info = Some(response.clone());
        let parser = Parser { file_name: input.file_name.into(), response: Some(response.clone()), url_encode: true, interaction: interaction.clone(), ..Default::default() };
        let parsed = (|| -> Result<(), String> {
            if response.is_success() {
                let url = if self.url.is_empty() { response.text.clone() } else { parser.parse(&self.url)? };
                if url.is_empty() && self.url.contains("{output:") {
                    result.is_url_expected = false;
                }
                if is_shortened_url {
                    result.shortened_url = url;
                } else {
                    result.url = url;
                }
                result.thumbnail_url = parser.parse(&self.thumbnail_url)?;
                result.deletion_url = parser.parse(&self.deletion_url)?;
                result.is_success = true;
            } else if !self.error_message.is_empty() {
                let message = parser.parse(&self.error_message)?;
                if !message.is_empty() {
                    result.errors.insert(0, message);
                }
            }
            Ok(())
        })();
        if let Err(e) = parsed {
            let host = url::host_name(&self.request_url);
            result.errors.insert(0, format!("{}\n\n{e}", tr(s::CustomUploaderItem_Unable_to_parse_response).replace("{0}", &host)));
        }
    }

    /// Rejects files older than 12.3.1 and migrates the `$...$` syntax of files up to 13.7.1
    /// (`CheckBackwardCompatibility`).
    pub fn check_backward_compatibility(&mut self) -> anyhow::Result<()> {
        if self.version.is_empty() || compare_version(&self.version, "12.3.1").is_le() {
            anyhow::bail!("{}: {}", tr(s::CustomUploaderItem_Unsupported_custom_uploader), self.display_name());
        }
        // Query parameters in the request URL move to `Parameters`.
        let query = url::parse_query(&self.request_url);
        if !query.is_empty() {
            let params = self.parameters.get_or_insert_with(IndexMap::new);
            for (k, v) in query {
                params.entry(k).or_insert(v);
            }
            self.request_url = url::remove_query(&self.request_url).to_string();
        }
        if compare_version(&self.version, "13.7.1").is_le() {
            self.request_url = migrate_old_syntax(&self.request_url);
            for map in [&mut self.parameters, &mut self.headers, &mut self.arguments].into_iter().flatten() {
                for v in map.values_mut() {
                    *v = migrate_old_syntax(v);
                }
            }
            self.data = replace_ignore_case(&replace_ignore_case(&self.data, "$input$", "{input}"), "$filename$", "{filename}");
            for f in [&mut self.url, &mut self.thumbnail_url, &mut self.deletion_url, &mut self.error_message] {
                *f = migrate_old_syntax(f);
            }
            self.version = sharex_core::settings::SHAREX_VERSION.into();
        }
        Ok(())
    }
}

fn replace_ignore_case(text: &str, from: &str, to: &str) -> String {
    let lower = text.to_lowercase();
    let from_lower = from.to_lowercase();
    if from.is_empty() || lower.len() != text.len() {
        return text.replace(from, to);
    }
    let mut out = String::new();
    let mut i = 0;
    while let Some(p) = lower[i..].find(&from_lower) {
        out.push_str(&text[i..i + p]);
        out.push_str(to);
        i += p + from.len();
    }
    out.push_str(&text[i..]);
    out
}

/// `$name$` to `{name}`, with `{` and `}` escaped.
fn migrate_old_syntax(input: &str) -> String {
    let mut out = String::new();
    let mut start = true;
    let mut chars = input.chars();
    while let Some(c) = chars.next() {
        match c {
            '$' => {
                out.push(if start { '{' } else { '}' });
                start = !start;
            }
            '\\' => {
                chars.next();
            }
            '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sxcu() {
        let text = r#"{
  "Version": "14.0.0",
  "Name": "Example",
  "DestinationType": "ImageUploader, FileUploader",
  "RequestMethod": "POST",
  "RequestURL": "https://example.com/upload?key=abc",
  "Body": "MultipartFormData",
  "FileFormName": "file",
  "URL": "{json:url}"
}"#;
        let item = CustomUploaderItem::from_json(text).unwrap();
        assert!(item.destination_type.contains(CustomUploaderDestinationType::FileUploader));
        assert_eq!(item.request_url, "https://example.com/upload");
        assert_eq!(item.parameters.as_ref().unwrap()["key"], "abc");
        let i: Arc<dyn Interaction> = Arc::new(NoInteraction);
        assert_eq!(item.request_url(&Input { file_name: "a.png", input: "" }, &i).unwrap(), "https://example.com/upload?key=abc");
        let back = CustomUploaderItem::from_json(&item.to_json()).unwrap();
        assert_eq!(back, item);
        let mut result = UploadResult::default();
        let response = ResponseInfo { status: 200, text: r#"{"url":"https://x/y.png"}"#.into(), ..Default::default() };
        item.parse_response(&mut result, &response, &Input { file_name: "a.png", input: "" }, false, &i);
        assert_eq!(result.url, "https://x/y.png");
    }

    #[test]
    fn migration() {
        assert_eq!(migrate_old_syntax("$json:url$ {x}"), "{json:url} \\{x\\}");
        let old = r#"{"Version":"13.0.0","RequestURL":"https://a.com","URL":"$json:link$"}"#;
        assert_eq!(CustomUploaderItem::from_json(old).unwrap().url, "{json:link}");
        assert!(CustomUploaderItem::from_json(r#"{"RequestURL":"https://a.com"}"#).is_err());
    }
}
