//! `parity`: compares a screenshot of the Rust app with the same screen of the Avalonia ShareX.
//!
//!   parity compare REFERENCE.png PORT.png OUT_DIR [--threshold N] [--no-crop] [--fail] [--max-percent P]
//!       Writes side-by-side.png, diff.png and overlay.png to OUT_DIR and prints how much differs, and where.
//!       Exit code 1 with --fail when anything differs, or with --max-percent when more than P percent of the
//!       compared pixels differ; 2 for a usage error.
//!   parity align REFERENCE.png PORT.png X Y W H [--range N]
//!       Finds the offset (within N pixels, default 4) at which the region X Y W H of the reference matches the port
//!       best: a layout shift, such as a toolbar one pixel off.

use anyhow::{bail, Context, Result};
use parity::align::best_shifts;
use parity::{compare, CompareOptions};
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("compare") => run_compare(&args[1..]),
        Some("align") => run_align(&args[1..]),
        _ => {
            eprintln!("{}", include_str!("usage.txt"));
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("parity: {e:#}");
            ExitCode::from(2)
        }
    }
}

/// Splits `--name value` and `--flag` options from the positional arguments.
fn parse(args: &[String], with_value: &[&str], flags: &[&str]) -> Result<(Vec<String>, Vec<(String, String)>)> {
    let mut positional = Vec::new();
    let mut options = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if let Some(name) = arg.strip_prefix("--") {
            if with_value.contains(&name) {
                options.push((name.to_string(), it.next().with_context(|| format!("--{name} needs a value"))?.clone()));
            } else if flags.contains(&name) {
                options.push((name.to_string(), String::new()));
            } else {
                bail!("unknown option --{name}");
            }
        } else {
            positional.push(arg.clone());
        }
    }
    Ok((positional, options))
}

fn run_compare(args: &[String]) -> Result<ExitCode> {
    let (pos, opts) = parse(args, &["threshold", "max-percent"], &["no-crop", "fail"])?;
    let [reference, port, out] = pos.as_slice() else { bail!("compare needs REFERENCE.png PORT.png OUT_DIR") };
    let get = |name: &str| opts.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
    let options = CompareOptions {
        threshold: get("threshold").map(|v| v.parse()).transpose().context("--threshold is 0 to 255")?.unwrap_or(8),
        crop_border: get("no-crop").is_none(),
        ..Default::default()
    };
    let max_percent: Option<f64> = get("max-percent").map(|v| v.parse()).transpose().context("--max-percent is a number")?;

    let a = image::open(reference).with_context(|| format!("reading {reference}"))?.into_rgba8();
    let b = image::open(port).with_context(|| format!("reading {port}"))?.into_rgba8();
    let result = compare(&a, &b, &options);
    std::fs::create_dir_all(out).with_context(|| format!("creating {out}"))?;
    for (name, image) in [("side-by-side.png", &result.side_by_side), ("diff.png", &result.diff), ("overlay.png", &result.overlay)] {
        let path = Path::new(out).join(name);
        image.save(&path).with_context(|| format!("writing {}", path.display()))?;
    }

    let r = &result.report;
    if let Some((sa, sb)) = r.size_differs {
        println!("size differs: reference {}x{}, port {}x{} (the overlap is compared)", sa.0, sa.1, sb.0, sb.1);
    }
    if r.differing == 0 {
        println!("no pixels differ (threshold {}, {} compared)", options.threshold, r.compared);
    } else {
        println!("{} of {} pixels differ ({:.3}%, threshold {})", r.differing, r.compared, r.percent(), options.threshold);
        if let Some(b) = r.bounds {
            println!("bounds: x {}..{}, y {}..{}", b.x, b.x + b.width - 1, b.y, b.y + b.height - 1);
        }
        for (i, region) in r.regions.iter().take(20).enumerate() {
            let q = region.rect;
            println!("  {:>2}. x {}..{}, y {}..{} ({}x{}), {} pixels", i + 1, q.x, q.x + q.width - 1, q.y, q.y + q.height - 1, q.width, q.height, region.pixels);
        }
        if r.regions.len() > 20 {
            println!("  ... and {} smaller regions", r.regions.len() - 20);
        }
    }
    let failed = (opts.iter().any(|(n, _)| n == "fail") && !r.identical()) || max_percent.is_some_and(|p| r.percent() > p);
    Ok(if failed { ExitCode::from(1) } else { ExitCode::SUCCESS })
}

fn run_align(args: &[String]) -> Result<ExitCode> {
    let (pos, opts) = parse(args, &["range"], &[])?;
    let [reference, port, x, y, w, h] = pos.as_slice() else { bail!("align needs REFERENCE.png PORT.png X Y W H") };
    let region: Vec<i64> = [x, y, w, h].iter().map(|v| v.parse::<i64>()).collect::<Result<_, _>>().context("X Y W H are whole numbers")?;
    let range: i64 = opts.iter().find(|(n, _)| n == "range").map(|(_, v)| v.parse()).transpose().context("--range is a whole number")?.unwrap_or(4);
    let a = image::open(reference).with_context(|| format!("reading {reference}"))?.into_rgba8();
    let b = image::open(port).with_context(|| format!("reading {port}"))?.into_rgba8();
    let all = best_shifts(&a, &b, (region[0], region[1], region[2], region[3]), range);
    let best = all[0];
    let none = all.iter().find(|s| s.dx == 0 && s.dy == 0).map(|s| s.error).unwrap_or(0);
    if best.dx == 0 && best.dy == 0 {
        println!("no shift: the region matches best where it is (error {})", best.error);
    } else {
        println!("the port is shifted by dx={} dy={} (error {} there, {} where it is)", best.dx, best.dy, best.error, none);
    }
    Ok(ExitCode::SUCCESS)
}
