//! `parity`: compares a screenshot of the Rust app with the same screen of the Avalonia ShareX.
//!
//!   parity compare REFERENCE.png PORT.png OUT_DIR [--threshold N] [--crop-border] [--align-rows] [--fail] [--max-percent P]
//!       Writes side-by-side.png, diff.png and overlay.png to OUT_DIR and prints how much differs, and where.
//!       --crop-border drops a black window border (up to 3 pixels a side) from each image first; the amounts are
//!       printed and the boxes stay in the reference's own coordinates. --align-rows compares content that only moved
//!       up or down with itself (same width needed); the boxes are then in the port's coordinates. Exit code 1 with
//!       --fail when anything differs, or with --max-percent when the sizes differ or more than P percent of the
//!       compared pixels differ; 2 for a usage error.
//!   parity batch REFERENCE_DIR PORT_DIR OUT_DIR [same options] [--focus N]
//!       Pairs the .png files of both folders by path, and for each screen that differs writes a reference | port |
//!       difference composite and up to N (default 3) zoomed crops of the largest areas; report.md lists every
//!       screen. --fail and --max-percent apply to every screen, and a missing screen fails --max-percent.
//!   parity publish OUT_DIR --pr N [--repo OWNER/NAME] [--remote origin] [--branch parity-assets] [--dry-run]
//!       Commits report.md and its images under pr-N/ on the assets branch (git plumbing, no force-push) and creates
//!       or updates one comment on the pull request with `gh`. Refuses a public repository without --allow-public.
//!       Run it from a clone of the repository.
//!   parity align REFERENCE.png PORT.png X Y W H [--range N]
//!       Finds the offset (within N pixels, default 4) at which the region X Y W H of the reference matches the port
//!       best: a layout shift, such as a toolbar one pixel off.

use anyhow::{bail, Context, Result};
use parity::align::best_shifts;
use parity::batch::{self, BatchOptions, Outcome};
use parity::publish;
use parity::{compare, CompareOptions};
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("compare") => run_compare(&args[1..]),
        Some("align") => run_align(&args[1..]),
        Some("batch") => run_batch(&args[1..]),
        Some("publish") => run_publish(&args[1..]),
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

/// The positional arguments and the `(name, value)` options (a flag has an empty value).
type Parsed = (Vec<String>, Vec<(String, String)>);

/// Splits `--name value` and `--flag` options from the positional arguments.
fn parse(args: &[String], with_value: &[&str], flags: &[&str]) -> Result<Parsed> {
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
    let (pos, opts) = parse(args, &["threshold", "max-percent"], &["crop-border", "align-rows", "fail"])?;
    let [reference, port, out] = pos.as_slice() else { bail!("compare needs REFERENCE.png PORT.png OUT_DIR") };
    let (options, max_percent) = compare_options(&opts)?;

    let a = image::open(reference).with_context(|| format!("reading {reference}"))?.into_rgba8();
    let b = image::open(port).with_context(|| format!("reading {port}"))?.into_rgba8();
    let result = compare(&a, &b, &options);
    std::fs::create_dir_all(out).with_context(|| format!("creating {out}"))?;
    for (name, image) in [("side-by-side.png", &result.side_by_side), ("diff.png", &result.diff), ("overlay.png", &result.overlay)] {
        let path = Path::new(out).join(name);
        image.save(&path).with_context(|| format!("writing {}", path.display()))?;
    }

    let r = &result.report;
    if r.crop_reference != (0, 0) || r.crop_port != (0, 0) {
        println!("cropped the border: reference {},{} from the left and top, port {},{}", r.crop_reference.0, r.crop_reference.1, r.crop_port.0, r.crop_port.1);
    }
    if !r.shifted.is_empty() || r.removed_rows > 0 {
        let moved: u32 = r.shifted.iter().map(|b| b.height).sum();
        println!("rows aligned: {moved} rows only moved, {} rows removed (boxes are in the port's coordinates)", r.removed_rows);
    }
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
    let failed = (opts.iter().any(|(n, _)| n == "fail") && !r.identical()) || max_percent.is_some_and(|p| r.size_differs.is_some() || r.percent() > p);
    Ok(if failed { ExitCode::from(1) } else { ExitCode::SUCCESS })
}

/// The comparison options shared by `compare` and `batch`, and `--max-percent`.
fn compare_options(opts: &[(String, String)]) -> Result<(CompareOptions, Option<f64>)> {
    let get = |name: &str| opts.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
    let options = CompareOptions {
        threshold: get("threshold").map(|v| v.parse()).transpose().context("--threshold is 0 to 255")?.unwrap_or(8),
        crop_border: opts.iter().any(|(n, _)| n == "crop-border"),
        align_rows: opts.iter().any(|(n, _)| n == "align-rows"),
        ..Default::default()
    };
    let max_percent: Option<f64> = get("max-percent").map(|v| v.parse()).transpose().context("--max-percent is a number")?;
    if max_percent.is_some_and(|p| !p.is_finite() || p < 0.0) {
        bail!("--max-percent is a number from 0 up");
    }
    Ok((options, max_percent))
}

fn run_batch(args: &[String]) -> Result<ExitCode> {
    let (pos, opts) = parse(args, &["threshold", "max-percent", "focus"], &["crop-border", "align-rows", "fail"])?;
    let [reference, port, out] = pos.as_slice() else { bail!("batch needs REFERENCE_DIR PORT_DIR OUT_DIR") };
    let (compare, max_percent) = compare_options(&opts)?;
    let focus = opts.iter().find(|(n, _)| n == "focus").map(|(_, v)| v.parse()).transpose().context("--focus is a whole number")?.unwrap_or(3);
    let screens = batch::run(Path::new(reference), Path::new(port), Path::new(out), &BatchOptions { compare, focus })?;
    let mut failed = false;
    for s in &screens {
        let line = match &s.outcome {
            Outcome::Identical => "identical".to_string(),
            Outcome::Differs(r) => format!("differs, {:.3}% of pixels, {} areas", r.percent(), r.regions.len()),
            Outcome::MissingInPort => "missing in port".to_string(),
            Outcome::MissingInReference => "missing in reference".to_string(),
            Outcome::Unreadable(e) => format!("unreadable: {e}"),
        };
        println!("{}: {line}", s.name);
        let fails_max = match (&s.outcome, max_percent) {
            (Outcome::Differs(r), Some(p)) => r.size_differs.is_some() || r.removed_rows > 0 || r.percent() > p,
            (Outcome::Identical, _) | (_, None) => false,
            (_, Some(_)) => true,
        };
        let fails_any = opts.iter().any(|(n, _)| n == "fail") && !matches!(s.outcome, Outcome::Identical);
        failed |= fails_max || fails_any;
    }
    println!("report: {}", Path::new(out).join("report.md").display());
    Ok(if failed { ExitCode::from(1) } else { ExitCode::SUCCESS })
}

fn run_publish(args: &[String]) -> Result<ExitCode> {
    let (pos, opts) = parse(args, &["pr", "repo", "remote", "branch"], &["dry-run", "allow-public"])?;
    let [out] = pos.as_slice() else { bail!("publish needs OUT_DIR (the folder batch wrote)") };
    let get = |name: &str| opts.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
    let has = |name: &str| opts.iter().any(|(n, _)| n == name);
    let pr: u64 = get("pr").context("publish needs --pr N")?.parse().context("--pr is a pull request number")?;
    let remote = get("remote").unwrap_or_else(|| "origin".into());
    let branch = get("branch").unwrap_or_else(|| "parity-assets".into());
    let out = Path::new(out);
    let md = std::fs::read_to_string(out.join("report.md")).with_context(|| format!("reading {}", out.join("report.md").display()))?;
    let mut files: Vec<(String, std::path::PathBuf)> = vec![("report.md".into(), out.join("report.md"))];
    for image in publish::linked_images(&md) {
        // Links spell spaces as %20; the file and its published path keep them.
        let name = image.replace("%20", " ");
        let path = out.join(&name);
        if !path.is_file() {
            bail!("report.md links {image}, which is not in {}", out.display());
        }
        files.push((name, path));
    }
    let repo = match get("repo") {
        Some(r) => r,
        None => publish::current_repo().context("finding the repository (pass --repo OWNER/NAME)")?,
    };
    if !publish::is_private(&repo).context("checking the repository's visibility")? && !has("allow-public") {
        bail!("{repo} is public, so the screenshots would be public too; pass --allow-public to publish anyway");
    }
    let prefix = format!("pr-{pr}");
    let here = Path::new(".");
    if has("dry-run") {
        let preview = out.join("comment.md");
        std::fs::write(&preview, publish::comment_body(&md, &format!("https://github.com/{repo}/raw/COMMIT/{prefix}")))?;
        println!("dry run: would commit {} files under {prefix}/ on {remote} {branch} and comment on {repo}#{pr}", files.len());
        for (path, _) in &files {
            println!("  {prefix}/{path}");
        }
        println!("comment preview: {}", preview.display());
        return Ok(ExitCode::SUCCESS);
    }
    let (commit, _) = publish::commit_assets(here, &remote, &branch, &prefix, &files, &format!("Parity report images for pull request {pr}"))?;
    publish::push(here, &remote, &commit, &branch)?;
    let body = out.join("comment.md");
    std::fs::write(&body, publish::comment_body(&md, &format!("https://github.com/{repo}/raw/{commit}/{prefix}")))?;
    let url = publish::upsert_comment(&repo, pr, &body)?;
    println!("pushed {} files to {branch} ({}), comment: {url}", files.len(), &commit[..commit.len().min(10)]);
    Ok(ExitCode::SUCCESS)
}

fn run_align(args: &[String]) -> Result<ExitCode> {
    let (pos, opts) = parse(args, &["range"], &[])?;
    let [reference, port, x, y, w, h] = pos.as_slice() else { bail!("align needs REFERENCE.png PORT.png X Y W H") };
    let region: Vec<i64> = [x, y, w, h].iter().map(|v| v.parse::<i64>()).collect::<Result<_, _>>().context("X Y W H are whole numbers")?;
    let range: i64 = opts.iter().find(|(n, _)| n == "range").map(|(_, v)| v.parse()).transpose().context("--range is a whole number")?.unwrap_or(4);
    if !(0..=64).contains(&range) {
        bail!("--range is 0 to 64");
    }
    if region[2] <= 0 || region[3] <= 0 {
        bail!("W and H must be above 0");
    }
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
