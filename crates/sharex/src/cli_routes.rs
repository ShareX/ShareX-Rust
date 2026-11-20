//! Command-line routing and upload commands (`R008 §3.10`, ported from `XerahS.CLI/Commands/RouteCommand.cs`).
//!
//! Usage:
//!   sharex route list
//!   sharex route set <extension> <uploader>
//!   sharex route remove <extension>
//!   sharex route explain [--as-file] <file>
//!   sharex upload [--as-file] [--explain] [--uploader <target>] <file>

use sharex_core::AppPaths;
use sharex_core::settings::{self, ApplicationConfig};
use sharex_uploaders::routes::{self, RouteOutcome, RouteStore, RouteTarget};
use sharex_uploaders::{DataKind, Destinations, Job, NoInteraction, UploadersConfig};
use std::path::Path;
use std::sync::Arc;

/// Checks if the command line invokes `route` or `upload`; if so, runs it and returns `Some(exit_code)`.
pub fn try_run(args: &[String]) -> Option<i32> {
    let sub_idx = args.iter().position(|a| !a.starts_with('-'))?;
    let cmd = args[sub_idx].as_str();
    if cmd != "route" && cmd != "upload" {
        return None;
    }

    let paths = AppPaths::detect(args);
    let backup = paths.backup_folder();
    let app_config: ApplicationConfig = settings::load(&paths.application_config_file(), Some(&backup));
    let custom_dir = app_config.custom_uploaders_config_path.as_deref().unwrap_or("");
    let uploaders_path = paths.uploaders_config_file(custom_dir);
    let uploaders = UploadersConfig::load(&uploaders_path, Some(&backup));
    let routes_store = RouteStore::load(paths.file_type_routes_file(custom_dir), paths.sandbox);
    let rest = &args[sub_idx + 1..];

    let code = match cmd {
        "route" => run_route(rest, &app_config, &uploaders, &routes_store),
        "upload" => run_upload(rest, &app_config, &uploaders, &routes_store),
        _ => unreachable!(),
    };
    Some(code)
}

fn default_destinations(config: &ApplicationConfig) -> Destinations {
    let task = &config.default_task_settings;
    Destinations {
        image: task.image_destination.clone(),
        image_file: task.image_file_destination.clone(),
        text: task.text_destination.clone(),
        text_file: task.text_file_destination.clone(),
        file: task.file_destination.clone(),
        url_shortener: task.url_shortener_destination.clone(),
    }
}

fn data_kind_for(path: &Path, app_config: &ApplicationConfig, as_file: bool) -> DataKind {
    if as_file {
        return DataKind::File;
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let adv = app_config.default_task_settings.advanced();
    if adv.image_extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext)) {
        DataKind::Image
    } else if adv.text_extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext)) {
        DataKind::Text
    } else {
        DataKind::File
    }
}

fn run_route(args: &[String], app_config: &ApplicationConfig, uploaders: &UploadersConfig, store: &RouteStore) -> i32 {
    let Some(sub) = args.first().map(String::as_str) else {
        print_route_usage();
        return 1;
    };
    match sub {
        "list" => {
            let table = store.snapshot();
            if table.file_type_overrides.is_empty() {
                println!("No file type routes. Add one with: sharex route set <extension> <uploader>");
                return 0;
            }
            for r in &table.file_type_overrides {
                let target_desc = match RouteTarget::resolve(&r.target, uploaders) {
                    Ok(t) => format!("{} ({})", t.describe(), t.canonical_target()),
                    Err(_) => format!("(missing target '{}')", r.target),
                };
                println!(".{:<10} -> {target_desc}", r.extension);
            }
            0
        }
        "set" => {
            if args.len() < 3 {
                eprintln!("Usage: sharex route set <extension> <uploader>");
                return 1;
            }
            let ext_arg = &args[1];
            let target_arg = args[2..].join(" ");
            let target = match RouteTarget::resolve(&target_arg, uploaders) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("{e}");
                    return 1;
                }
            };
            match store.set_route(ext_arg, &target) {
                Ok(ext) => {
                    println!(".{ext} -> {} ({})", target.describe(), target.canonical_target());
                    0
                }
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            }
        }
        "remove" | "rm" => {
            if args.len() < 2 {
                eprintln!("Usage: sharex route remove <extension>");
                return 1;
            }
            let ext_display = args[1].trim().trim_start_matches('.');
            match store.remove_route(&args[1]) {
                Ok(true) => {
                    println!("Removed the route for .{ext_display}.");
                    0
                }
                Ok(false) => {
                    println!("No route for .{ext_display}.");
                    1
                }
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            }
        }
        "explain" => {
            let mut as_file = false;
            let mut file = None;
            for arg in &args[1..] {
                if arg == "--as-file" {
                    as_file = true;
                } else if !arg.starts_with('-') && file.is_none() {
                    file = Some(arg.as_str());
                }
            }
            let Some(file) = file else {
                eprintln!("Usage: sharex route explain [--as-file] <file>");
                return 1;
            };
            explain_file(file, as_file, None, app_config, uploaders, store)
        }
        _ => {
            print_route_usage();
            1
        }
    }
}

fn run_upload(args: &[String], app_config: &ApplicationConfig, uploaders: &UploadersConfig, store: &RouteStore) -> i32 {
    let mut as_file = false;
    let mut explain = false;
    let mut uploader_arg: Option<String> = None;
    let mut file: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--as-file" => as_file = true,
            "--explain" => explain = true,
            "--uploader" | "--instance" => {
                if i + 1 < args.len() {
                    i += 1;
                    uploader_arg = Some(args[i].clone());
                } else {
                    eprintln!("{} requires an uploader name or ID.", args[i]);
                    return 1;
                }
            }
            a if !a.starts_with('-') && file.is_none() => file = Some(a.to_string()),
            _ => {}
        }
        i += 1;
    }

    let Some(file_str) = file else {
        eprintln!("Usage: sharex upload [--as-file] [--explain] [--uploader <target>] <file>");
        return 1;
    };

    let explicit = match uploader_arg {
        Some(ref q) => match RouteTarget::resolve(q, uploaders) {
            Ok(t) => Some(t),
            Err(e) => {
                eprintln!("{e}");
                return 1;
            }
        },
        None => None,
    };

    if explain {
        return explain_file(&file_str, as_file, explicit.as_ref(), app_config, uploaders, store);
    }

    let path = Path::new(&file_str);
    let data = match std::fs::read(path) {
        Ok(d) => Arc::<[u8]>::from(d),
        Err(e) => {
            eprintln!("Cannot read '{}': {e}", path.display());
            return 1;
        }
    };
    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| file_str.clone());
    let destinations = default_destinations(app_config);
    let table = store.snapshot();
    let filters = &app_config.default_task_settings.upload().uploader_filters;
    let kind = data_kind_for(path, app_config, as_file);
    let job = Job { proxy: sharex_app::upload::job_proxy(app_config), ..Job::default() };
    let interaction: Arc<dyn sharex_uploaders::Interaction> = Arc::new(NoInteraction);

    let result = routes::upload_with_routes(
        &job,
        uploaders,
        &destinations,
        &table,
        filters,
        explicit.as_ref(),
        kind,
        data,
        &file_name,
        &interaction,
    );
    if !result.errors.is_empty() {
        eprintln!("{}", result.errors_text());
        return 1;
    }
    let out = result.best_url();
    if !out.is_empty() {
        println!("{out}");
    }
    0
}

fn explain_file(
    file: &str,
    as_file: bool,
    explicit: Option<&RouteTarget>,
    app_config: &ApplicationConfig,
    uploaders: &UploadersConfig,
    store: &RouteStore,
) -> i32 {
    let path = Path::new(file);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| file.to_string());
    let destinations = default_destinations(app_config);
    let table = store.snapshot();
    let filters = &app_config.default_task_settings.upload().uploader_filters;
    let kind = data_kind_for(path, app_config, as_file);

    match routes::resolve_upload_route(uploaders, &destinations, &table, filters, explicit, kind, &name) {
        RouteOutcome::Resolved(res) => {
            println!("{name} -> {} ({})", res.target.describe(), res.target.canonical_target());
            println!("Rule: {}", res.rule_description);
            0
        }
        RouteOutcome::BrokenRoute { extension, missing_target } => {
            println!("{name} -> broken route (missing uploader '{missing_target}')");
            println!("Rule: file type route for .{extension} points to a missing or removed uploader (upload will stop rather than redirect).");
            1
        }
    }
}

fn print_route_usage() {
    eprintln!("Usage:");
    eprintln!("  sharex route list");
    eprintln!("  sharex route set <extension> <uploader>");
    eprintln!("  sharex route remove <extension>");
    eprintln!("  sharex route explain [--as-file] <file>");
}
