//! The application state (`ApplicationState` in ShareX): paths, settings and the task list.

use gpui::{App, Global};
use sharex_core::settings::{self, ApplicationConfig, HotkeysConfig, TaskSettings};
use sharex_core::AppPaths;
use std::path::PathBuf;

pub struct AppState {
    pub paths: AppPaths,
    pub config: ApplicationConfig,
    pub hotkeys: HotkeysConfig,
    pub uploaders: sharex_uploaders::UploadersConfig,
    pub routes: sharex_uploaders::RouteStore,
    /// Where destination instances keep their credentials (R008 §3.9).
    pub secrets: std::sync::Arc<sharex_uploaders::oauth::secrets::PlatformSecretStore>,
    /// Finished and running tasks shown in the main window, oldest first.
    pub tasks: Vec<crate::tasks::TaskItem>,
    pub next_task_id: u64,
    /// The last region captured, for `LastRegion`.
    pub last_region: Option<sharex_capture::PixelRect>,
    /// Each region of the last region capture (`RegionCaptureIntegration.LastRegionRectangles`).
    pub last_regions: Vec<sharex_capture::PixelRect>,
    /// Why the application settings could not be saved, for the tip [`watch_save_failures`] shows
    /// (`SettingsSaveFailed`).
    save_failure: Option<String>,
}

impl Global for AppState {}

/// `Settings_SettingsSaveFailed`'s message: the anti-virus hint when the file was blocked (`FileHelpers.IsAccessBlocked`:
/// access denied or not found), else the error itself.
pub(crate) fn save_failure_message(error: &anyhow::Error) -> String {
    let blocked = error
        .chain()
        .filter_map(|c| c.downcast_ref::<std::io::Error>())
        .any(|e| matches!(e.kind(), std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::NotFound));
    if blocked {
        sharex_l10n::tr(sharex_l10n::main::YourAntiVirusSoftwareOrTheControlledFolderAccessFeatureInWindowsCouldBeBlockingShareX).to_owned()
    } else {
        format!("{error:#}")
    }
}

/// `SettingManager.Settings_SettingsSaveFailed`: a tip, "ShareX - Failed to save settings", for 5 seconds, after a save
/// of the application settings failed.
pub fn watch_save_failures(cx: &mut App) {
    cx.observe_global::<AppState>(|cx| {
        // Only taken when there is one: taking it notifies this observer again.
        if AppState::get(cx).save_failure.is_none() {
            return;
        }
        let Some(message) = AppState::get_mut(cx).save_failure.take() else { return };
        let title = format!("ShareX - {}", sharex_l10n::tr(sharex_l10n::main::FailedToSaveSettings));
        crate::notification::show_tip(&message, &title, Some(5000), cx);
    })
    .detach();
}

impl AppState {
    pub fn load(paths: AppPaths) -> Self {
        let backup = paths.backup_folder();
        // `HelpersOptions.ShareXSpecialFolders`: `%ShareXImageEffects%` in image effect paths.
        sharex_core::paths::set_sharex_special_folders(vec![("ShareXImageEffects".into(), paths.image_effects_folder())]);
        let upload_disabled = sharex_core::sys::disable_upload_policy();
        let mut config: ApplicationConfig = settings::load(&paths.application_config_file(), Some(&backup));
        settings::compat::application_config(&mut config, upload_disabled);
        let hotkeys_path = paths.hotkeys_config_file(config.custom_hotkeys_config_path.as_deref().unwrap_or(""));
        let mut hotkeys: HotkeysConfig = settings::load(&hotkeys_path, Some(&backup));
        settings::compat::hotkeys_config(&mut hotkeys, &config.application_version, upload_disabled);
        let custom_uploaders_dir = config.custom_uploaders_config_path.as_deref().unwrap_or("");
        let uploaders_path = paths.uploaders_config_file_for(&config);
        let mut uploaders = sharex_uploaders::UploadersConfig::load(&uploaders_path, Some(&backup));
        uploaders.backward_compatibility();
        let routes_path = paths.file_type_routes_file(custom_uploaders_dir);
        let routes = sharex_uploaders::RouteStore::load(routes_path, paths.sandbox);
        let secrets = std::sync::Arc::new(sharex_uploaders::oauth::secrets::PlatformSecretStore::for_personal_folder(&paths.personal_folder));
        // A Secrets.dat an earlier build wrote moves under the Windows data protection API (#971).
        if !paths.sandbox {
            secrets.migrate_fallback();
        }
        // Credentials an earlier build wrote into FileTypeRoutes.json move to the secret store.
        if !paths.sandbox
            && routes.snapshot().instances.iter().any(|i| sharex_uploaders::instances::has_inline_secrets(&i.settings))
            && let Err(e) = routes.update(|t| t.seal_inline_secrets(secrets.as_ref()))
        {
            log::warn!("{e}");
        }
        Self {
            paths,
            config,
            hotkeys,
            uploaders,
            routes,
            secrets,
            tasks: Vec::new(),
            next_task_id: 1,
            last_region: None,
            last_regions: Vec::new(),
            save_failure: None,
        }
    }

    pub fn get(cx: &App) -> &AppState {
        cx.global::<AppState>()
    }

    pub fn get_mut(cx: &mut App) -> &mut AppState {
        cx.global_mut::<AppState>()
    }

    /// Saves the application and hotkey settings (`SettingManager.SaveAllSettings`), unless in sandbox mode.
    pub fn save(&mut self) {
        if self.paths.sandbox {
            return;
        }
        let backup = self.paths.backup_folder();
        self.config.application_version = settings::SHAREX_VERSION.into();
        if let Err(e) = settings::save_private(&self.config, &self.paths.application_config_file(), Some(&backup)) {
            log::error!("saving application settings failed: {e:#}");
            self.save_failure = Some(save_failure_message(&e));
        }
        let mut hotkeys = self.hotkeys.clone();
        hotkeys.application_version = settings::SHAREX_VERSION.into();
        for h in &mut hotkeys.hotkeys {
            h.task_settings.cleanup();
        }
        let path = self.paths.hotkeys_config_file(self.config.custom_hotkeys_config_path.as_deref().unwrap_or(""));
        if let Err(e) = settings::save_private(&hotkeys, &path, Some(&backup)) {
            log::error!("saving hotkey settings failed: {e:#}");
        }
        self.save_uploaders();
    }

    /// Saves the uploader settings alone (`SettingManager.SaveUploadersConfigAsync`, which closing Destination settings
    /// runs), unless in sandbox mode.
    pub fn save_uploaders(&mut self) {
        if self.paths.sandbox {
            return;
        }
        let backup = self.paths.backup_folder();
        let path = self.paths.uploaders_config_file_for(&self.config);
        if let Err(e) = self.uploaders.save(&path, Some(&backup)) {
            log::error!("saving uploader settings failed: {e:#}");
            self.save_failure = Some(save_failure_message(&e));
        }
    }

    /// The default task settings for jobs started from menus (`TaskSettings.GetDefaultTaskSettings`).
    pub fn default_task_settings(&self) -> TaskSettings {
        self.config.default_task_settings.clone()
    }

    /// A workflow's settings resolved against the defaults.
    pub fn resolve(&self, task: &TaskSettings) -> TaskSettings {
        task.resolved(&self.config.default_task_settings)
    }

    pub fn screenshots_folder(&self) -> PathBuf {
        self.paths.screenshots_parent_folder(&self.config)
    }
}

/// Temporary folder used in `-sandbox` mode for outputs that must be written to a file (such as screen recordings and
/// URL downloads), keeping the user's personal folder untouched.
pub(crate) fn sandbox_temp_folder() -> PathBuf {
    std::env::temp_dir().join(format!("sharex-sandbox-{}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blocked_save_names_the_anti_virus() {
        let denied = anyhow::Error::from(std::io::Error::from(std::io::ErrorKind::PermissionDenied)).context("replacing ApplicationConfig.json");
        let hint = save_failure_message(&denied);
        assert!(hint.contains("anti-virus"), "{hint}");
        let other = anyhow::anyhow!("the disk is full");
        assert_eq!(save_failure_message(&other), "the disk is full");
    }

    #[cfg(unix)]
    #[test]
    fn save_writes_application_and_hotkey_configs_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = std::env::temp_dir().join(format!("sharex-app-state-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let paths = AppPaths { personal_folder: dir.clone(), portable: false, sandbox: false };
        let app_cfg = paths.application_config_file();
        let hk_cfg = paths.hotkeys_config_file("");
        std::fs::write(&app_cfg, "{}").unwrap();
        std::fs::write(&hk_cfg, "{}").unwrap();
        std::fs::set_permissions(&app_cfg, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::set_permissions(&hk_cfg, std::fs::Permissions::from_mode(0o644)).unwrap();

        let mut state = AppState::load(paths);
        state.save();

        let app_mode = std::fs::metadata(&app_cfg).unwrap().permissions().mode() & 0o777;
        let hk_mode = std::fs::metadata(&hk_cfg).unwrap().permissions().mode() & 0o777;
        assert_eq!(app_mode, 0o600, "ApplicationConfig.json must be owner-only");
        assert_eq!(hk_mode, 0o600, "HotkeysConfig.json must be owner-only");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loading_settings_an_older_sharex_saved_upgrades_them() {
        let dir = std::env::temp_dir().join(format!("sharex-app-state-upgrade-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = AppPaths { personal_folder: dir.clone(), portable: false, sandbox: true };
        std::fs::write(paths.application_config_file(), r#"{"ApplicationVersion":"16.0.0","CheckPreReleaseUpdates":true}"#).unwrap();
        std::fs::write(
            paths.uploaders_config_file("", false),
            r#"{"CustomUploadersList":[{"Version":"13.0.0","Name":"Old","DestinationType":"ImageUploader","RequestURL":"https://example.com/up?key=1","URL":"$json:url$"}]}"#,
        )
        .unwrap();

        let state = AppState::load(paths);
        assert_eq!(state.config.update_channel, sharex_core::enums::UpdateChannel::PreRelease);
        let item = &state.uploaders.custom_uploaders_list[0];
        assert_eq!(item.request_url, "https://example.com/up");
        assert_eq!(item.url, "{json:url}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_uploaders_records_save_failure_on_error() {
        let dir = std::env::temp_dir().join(format!("sharex-app-state-uploaders-err-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let paths = AppPaths { personal_folder: dir.clone(), portable: false, sandbox: false };
        let mut state = AppState::load(paths.clone());
        // Make the target UploadersConfig path a directory so saving fails cleanly.
        let uploaders_path = paths.uploaders_config_file("", false);
        std::fs::create_dir_all(&uploaders_path).unwrap();

        state.save_uploaders();
        assert!(state.save_failure.is_some(), "expected save_uploaders failure to surface");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sandbox_load_and_save_write_nothing_to_personal_folder() {
        let base = std::env::temp_dir().join(format!("sharex-app-state-sandbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let personal = base.join("ShareX");
        let paths = AppPaths { personal_folder: personal.clone(), portable: false, sandbox: true };

        let mut state = AppState::load(paths);
        state.paths.create_folders(&state.screenshots_folder());
        state.save();
        state.save_uploaders();
        assert_eq!(state.paths.log_file(), None);
        assert_eq!(state.paths.sftp_known_hosts_file(), None);
        assert!(!personal.exists(), "sandbox mode must not create {}", personal.display());
        let _ = std::fs::remove_dir_all(&base);
    }
}
