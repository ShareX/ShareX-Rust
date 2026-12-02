//! Minimal headless [`gpui::Platform`] for unit tests that exercise [`gpui::Application::run`]'s launch lifecycle
//! without a display server or main-thread requirement (macOS's real headless platform asserts the main thread).

use anyhow::Result;
use gpui::{
    Action, ActivityGuard, AnyWindowHandle, BackgroundExecutor, ClipboardItem, CursorStyle, DummyKeyboardMapper,
    ForegroundExecutor, Keymap, Menu, MenuItem, NoopTextSystem, OperatingSystem, PathPromptOptions, Platform,
    PlatformDisplay, PlatformDispatcher, PlatformKeyboardLayout, PlatformKeyboardMapper, PlatformTarget,
    PlatformTextSystem, PlatformWindow, Priority, RunnableVariant, Task, ThermalState, WindowAppearance,
    WindowParams,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::Duration;

struct TestDispatcher {
    main_thread: ThreadId,
    main_queue: Mutex<VecDeque<RunnableVariant>>,
}

impl TestDispatcher {
    fn new() -> Self {
        Self { main_thread: std::thread::current().id(), main_queue: Mutex::new(VecDeque::new()) }
    }

    fn drain_main(&self) {
        while let Some(runnable) = self.main_queue.lock().unwrap().pop_front() {
            runnable.run();
        }
    }
}

impl PlatformDispatcher for TestDispatcher {
    fn is_main_thread(&self) -> bool {
        std::thread::current().id() == self.main_thread
    }

    fn dispatch(&self, runnable: RunnableVariant, _priority: Priority) {
        self.main_queue.lock().unwrap().push_back(runnable);
    }

    fn dispatch_on_main_thread(&self, runnable: RunnableVariant, _priority: Priority) {
        self.main_queue.lock().unwrap().push_back(runnable);
    }

    fn dispatch_after(&self, _duration: Duration, _runnable: RunnableVariant) {}

    fn spawn_realtime(&self, _f: Box<dyn FnOnce() + Send>) {}
}

struct TestKeyboardLayout;

impl PlatformKeyboardLayout for TestKeyboardLayout {
    fn id(&self) -> &str {
        "us"
    }

    fn name(&self) -> &str {
        "US"
    }
}

/// A headless [`Platform`] that invokes `on_finish_launching` outside `App::update` — matching GPUI's real Windows,
/// Linux, and macOS platforms — drains main-thread tasks queued via `cx.spawn`, and records the titles of windows
/// requested through `cx.open_window`.
pub(crate) struct SilentStartupPlatform {
    dispatcher: Arc<TestDispatcher>,
    opened_titles: Rc<RefCell<Vec<String>>>,
}

impl SilentStartupPlatform {
    pub(crate) fn new() -> (Rc<Self>, Rc<RefCell<Vec<String>>>) {
        let opened_titles = Rc::new(RefCell::new(Vec::new()));
        let platform = Rc::new(Self { dispatcher: Arc::new(TestDispatcher::new()), opened_titles: opened_titles.clone() });
        (platform, opened_titles)
    }
}

impl Platform for SilentStartupPlatform {
    fn platform_info(&self) -> gpui::PlatformInfo {
        gpui::PlatformInfo { os: OperatingSystem::Unknown, target: PlatformTarget::Native }
    }

    fn background_executor(&self) -> BackgroundExecutor {
        BackgroundExecutor::new(self.dispatcher.clone())
    }

    fn foreground_executor(&self) -> ForegroundExecutor {
        ForegroundExecutor::new(self.dispatcher.clone())
    }

    fn text_system(&self) -> Arc<dyn PlatformTextSystem> {
        Arc::new(NoopTextSystem::new())
    }

    fn run(&self, on_finish_launching: Box<dyn 'static + FnOnce()>) {
        on_finish_launching();
        self.dispatcher.drain_main();
    }

    fn quit(&self) {}

    fn restart(&self, _binary_path: Option<PathBuf>, _arguments: Vec<OsString>) {}

    fn activate(&self, _ignoring_other_apps: bool) {}

    fn hide(&self) {}

    fn hide_other_apps(&self) {}

    fn unhide_other_apps(&self) {}

    fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>> {
        Vec::new()
    }

    fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        None
    }

    fn on_displays_changed(&self, _callback: Box<dyn FnMut()>) {}

    fn active_window(&self) -> Option<AnyWindowHandle> {
        None
    }

    fn open_window(&self, _handle: AnyWindowHandle, options: WindowParams) -> Result<Box<dyn PlatformWindow>> {
        let title = options.titlebar.and_then(|t| t.title).map(|t| t.to_string()).unwrap_or_default();
        self.opened_titles.borrow_mut().push(title);
        Err(anyhow::anyhow!("headless test platform does not create native windows"))
    }

    fn window_appearance(&self) -> WindowAppearance {
        WindowAppearance::Dark
    }

    fn open_url(&self, _url: &str) {}

    fn on_open_urls(&self, _callback: Box<dyn FnMut(Vec<String>)>) {}

    fn register_url_scheme(&self, _url: &str) -> Task<Result<()>> {
        Task::ready(Ok(()))
    }

    fn prompt_for_paths(&self, _options: PathPromptOptions) -> sharex_ui::open_dialog::OpenReceiver {
        unimplemented!("file prompts are not used by startup tests")
    }

    fn prompt_for_new_path(&self, _directory: &Path, _suggested_name: Option<&str>) -> sharex_ui::save_dialog::SaveReceiver {
        unimplemented!("save prompts are not used by startup tests")
    }

    fn can_select_mixed_files_and_dirs(&self) -> bool {
        false
    }

    fn reveal_path(&self, _path: &Path) {}

    fn open_with_system(&self, _path: &Path) {}

    fn on_quit(&self, _callback: Box<dyn FnMut() -> bool>) {}

    fn on_reopen(&self, _callback: Box<dyn FnMut()>) {}

    fn on_system_sleep(&self, _callback: Box<dyn FnMut()>) {}

    fn on_system_wake(&self, _callback: Box<dyn FnMut()>) {}

    fn set_menus(&self, _menus: Vec<Menu>, _keymap: &Keymap) {}

    fn set_dock_menu(&self, _menu: Vec<MenuItem>, _keymap: &Keymap) {}

    fn on_app_menu_action(&self, _callback: Box<dyn FnMut(&dyn Action)>) {}

    fn on_will_open_app_menu(&self, _callback: Box<dyn FnMut()>) {}

    fn on_validate_app_menu_command(&self, _callback: Box<dyn FnMut(&dyn Action) -> bool>) {}

    fn thermal_state(&self) -> ThermalState {
        ThermalState::Nominal
    }

    fn on_thermal_state_change(&self, _callback: Box<dyn FnMut()>) {}

    fn prevent_idle_sleep(&self, _reason: &str) -> Task<Result<ActivityGuard>> {
        Task::ready(Ok(ActivityGuard::noop()))
    }

    fn app_path(&self) -> Result<PathBuf> {
        Ok(PathBuf::new())
    }

    fn path_for_auxiliary_executable(&self, _name: &str) -> Result<PathBuf> {
        Ok(PathBuf::new())
    }

    fn set_cursor_style(&self, _style: CursorStyle) {}

    fn hide_cursor_until_mouse_moves(&self) {}

    fn is_cursor_visible(&self) -> bool {
        true
    }

    fn should_auto_hide_scrollbars(&self) -> bool {
        false
    }

    fn read_from_clipboard(&self) -> Option<ClipboardItem> {
        None
    }

    fn write_to_clipboard(&self, _item: ClipboardItem) {}

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn read_from_primary(&self) -> Option<ClipboardItem> {
        None
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn write_to_primary(&self, _item: ClipboardItem) {}

    #[cfg(target_os = "macos")]
    fn read_from_find_pasteboard(&self) -> Option<ClipboardItem> {
        None
    }

    #[cfg(target_os = "macos")]
    fn write_to_find_pasteboard(&self, _item: ClipboardItem) {}

    fn write_credentials(&self, _url: &str, _username: &str, _password: &[u8]) -> Task<Result<()>> {
        Task::ready(Ok(()))
    }

    fn read_credentials(&self, _url: &str) -> Task<Result<Option<(String, Vec<u8>)>>> {
        Task::ready(Ok(None))
    }

    fn delete_credentials(&self, _url: &str) -> Task<Result<()>> {
        Task::ready(Ok(()))
    }

    fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout> {
        Box::new(TestKeyboardLayout)
    }

    fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper> {
        Rc::new(DummyKeyboardMapper)
    }

    fn on_keyboard_layout_change(&self, _callback: Box<dyn FnMut()>) {}
}
