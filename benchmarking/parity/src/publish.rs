//! Posts a batch report to a pull request as one comment that later runs update in place.
//!
//! The images are committed to a branch of the same repository (`parity-assets` by default) with git plumbing, so the
//! working tree, the index and the checked-out branch are never touched, and the comment links them by commit. Only
//! people who can read the repository can see them. Each run replaces the files of its pull request (`pr-<N>/`) and
//! keeps the others. Commits are added on top of the branch, never forced. It runs `git` and `gh` on the machine it
//! is started on, so it costs no CI minutes. The idea (a sticky comment found by a hidden marker, images on a branch
//! of the same private repository) follows imuratalpay/ui-diff (MIT); the code is our own.

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The first line of the comment, used to find it again.
pub const MARKER: &str = "<!-- parity-report -->";
/// GitHub refuses comment bodies over 65,536 characters.
pub const MAX_BODY: usize = 65_000;

/// The relative image paths that `report.md` links (`](name/compare.png)`), in order, without duplicates.
pub fn linked_images(md: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in md.split("](").skip(1) {
        let Some(end) = part.find(')') else { continue };
        let link = &part[..end];
        let relative = !link.contains("://") && !link.starts_with('/') && !link.split('/').any(|c| c == "..");
        if relative && link.to_ascii_lowercase().ends_with(".png") && !out.iter().any(|l| l == link) {
            out.push(link.to_string());
        }
    }
    out
}

/// The comment: the marker, then the report with every image link pointing at `base_url`. A report too long for a
/// comment is cut at a line, with a link to the full one.
pub fn comment_body(md: &str, base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    let mut body = format!("{MARKER}\n");
    let mut rest = md;
    while let Some(i) = rest.find("](") {
        body.push_str(&rest[..i + 2]);
        rest = &rest[i + 2..];
        let end = rest.find(')').unwrap_or(rest.len());
        let link = &rest[..end];
        if linked_images(&format!("]({link})")).len() == 1 {
            body.push_str(&format!("{base}/{link}"));
        } else {
            body.push_str(link);
        }
        rest = &rest[end..];
    }
    body.push_str(rest);
    if body.len() > MAX_BODY {
        let note = format!("\n\n_The report was cut to fit a comment. Full report: {base}/report.md_\n");
        let mut cut = MAX_BODY - note.len();
        while !body.is_char_boundary(cut) {
            cut -= 1;
        }
        let cut = body[..cut].rfind('\n').unwrap_or(cut);
        body.truncate(cut);
        body.push_str(&note);
    }
    body
}

fn run(cmd: &mut Command) -> Result<String> {
    let out = cmd.stderr(Stdio::piped()).output().with_context(|| format!("running {cmd:?}"))?;
    if !out.status.success() {
        bail!("{cmd:?} failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn git(repo: &Path) -> Command {
    let mut c = Command::new("git");
    c.arg("-C").arg(repo);
    c
}

/// Commits `files` (published path, local file) under `prefix/` on top of `branch` of `remote`, replacing whatever was
/// under `prefix/` and keeping the rest. Returns the new commit and the one it builds on. Nothing is pushed.
pub fn commit_assets(repo: &Path, remote: &str, branch: &str, prefix: &str, files: &[(String, PathBuf)], message: &str) -> Result<(String, Option<String>)> {
    let heads = run(git(repo).args(["ls-remote", "--heads", remote, &format!("refs/heads/{branch}")]))?;
    let parent = if heads.is_empty() {
        None
    } else {
        run(git(repo).args(["fetch", "--quiet", "--no-tags", remote, &format!("refs/heads/{branch}")]))?;
        Some(run(git(repo).args(["rev-parse", "FETCH_HEAD"]))?)
    };
    let index = std::env::temp_dir().join(format!("parity-index-{}-{}", std::process::id(), prefix.replace('/', "_")));
    let _ = std::fs::remove_file(&index);
    let with_index = |args: &[&str]| -> Result<String> { run(git(repo).env("GIT_INDEX_FILE", &index).args(args)) };
    let result = (|| -> Result<String> {
        match &parent {
            Some(p) => with_index(&["read-tree", p])?,
            None => with_index(&["read-tree", "--empty"])?,
        };
        with_index(&["rm", "-r", "--cached", "--quiet", "--ignore-unmatch", "--", prefix])?;
        for (path, file) in files {
            let sha = run(git(repo).args(["hash-object", "-w", "--"]).arg(file))?;
            with_index(&["update-index", "--add", "--cacheinfo", &format!("100644,{sha},{prefix}/{path}")])?;
        }
        let tree = with_index(&["write-tree"])?;
        let mut commit = git(repo);
        commit.args(["commit-tree", &tree, "-m", message]);
        if let Some(p) = &parent {
            commit.args(["-p", p]);
        }
        run(&mut commit)
    })();
    let _ = std::fs::remove_file(&index);
    Ok((result?, parent))
}

/// Pushes `commit` to `branch` without forcing: it fails if someone else moved the branch since it was fetched.
pub fn push(repo: &Path, remote: &str, commit: &str, branch: &str) -> Result<()> {
    run(git(repo).args(["push", "--quiet", remote, &format!("{commit}:refs/heads/{branch}")]))
        .context("pushing the images (if the branch moved meanwhile, run publish again)")?;
    Ok(())
}

fn gh() -> Command {
    Command::new("gh")
}

/// `owner/name` of the repository `gh` sees from the current folder.
pub fn current_repo() -> Result<String> {
    run(gh().args(["repo", "view", "--json", "nameWithOwner", "--jq", ".nameWithOwner"]))
}

pub fn is_private(repo: &str) -> Result<bool> {
    Ok(run(gh().args(["api", &format!("repos/{repo}"), "--jq", ".private"]))? == "true")
}

/// Creates the comment on pull request `pr`, or updates the one an earlier run left. Returns its URL.
pub fn upsert_comment(repo: &str, pr: u64, body_file: &Path) -> Result<String> {
    let jq = format!(".[] | select(.body | startswith(\"{MARKER}\")) | .id");
    let ids = run(gh().args(["api", "--paginate", &format!("repos/{repo}/issues/{pr}/comments"), "--jq", &jq]))?;
    let field = format!("body=@{}", body_file.display());
    let url = match ids.lines().next() {
        Some(id) => run(gh().args(["api", "-X", "PATCH", &format!("repos/{repo}/issues/comments/{id}"), "-F", &field, "--jq", ".html_url"]))?,
        None => run(gh().args(["api", &format!("repos/{repo}/issues/{pr}/comments"), "-F", &field, "--jq", ".html_url"]))?,
    };
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MD: &str = "# Parity report\n\n| `a` | differs |\n\n## `a`\n\n![a](a/compare.png)\n\n![a](a/focus-1.png)\n\n[spec](https://example.com/x.png) [up](../x.png) ![a](a/compare.png)\n";

    #[test]
    fn only_relative_png_links_are_images_to_publish() {
        assert_eq!(linked_images(MD), vec!["a/compare.png".to_string(), "a/focus-1.png".to_string()]);
    }

    #[test]
    fn the_comment_starts_with_the_marker_and_links_the_commit() {
        let body = comment_body(MD, "https://github.com/o/r/raw/abc/pr-7/");
        assert!(body.starts_with(MARKER));
        assert!(body.contains("![a](https://github.com/o/r/raw/abc/pr-7/a/compare.png)"));
        assert!(body.contains("![a](https://github.com/o/r/raw/abc/pr-7/a/focus-1.png)"));
        assert!(body.contains("[spec](https://example.com/x.png)"));
        assert!(body.contains("[up](../x.png)"));
    }

    #[test]
    fn a_long_report_is_cut_with_a_link_to_the_full_one() {
        let md = "| `screen` | differs | 1% | 1 | |\n".repeat(5000);
        let body = comment_body(&md, "https://x/base");
        assert!(body.len() <= MAX_BODY);
        assert!(body.ends_with("Full report: https://x/base/report.md_\n"));
    }

    fn has_git() -> bool {
        Command::new("git").arg("--version").output().is_ok_and(|o| o.status.success())
    }

    #[test]
    fn assets_are_committed_per_pull_request_without_touching_the_work_tree() {
        if !has_git() {
            return;
        }
        let root = std::env::temp_dir().join(format!("parity-publish-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (remote, work) = (root.join("remote.git"), root.join("work"));
        std::fs::create_dir_all(&work).unwrap();
        run(Command::new("git").args(["init", "--quiet", "--bare"]).arg(&remote)).unwrap();
        run(Command::new("git").args(["init", "--quiet"]).arg(&work)).unwrap();
        for (k, v) in [("user.name", "t"), ("user.email", "t@example.com")] {
            run(git(&work).args(["config", k, v])).unwrap();
        }
        run(git(&work).args(["remote", "add", "origin"]).arg(&remote)).unwrap();
        let file = root.join("img.png");
        std::fs::write(&file, b"one").unwrap();

        let files = vec![("a/compare.png".to_string(), file.clone())];
        let (first, parent) = commit_assets(&work, "origin", "parity-assets", "pr-1", &files, "m").unwrap();
        assert_eq!(parent, None);
        push(&work, "origin", &first, "parity-assets").unwrap();
        let (second, parent) = commit_assets(&work, "origin", "parity-assets", "pr-2", &files, "m").unwrap();
        assert_eq!(parent.as_deref(), Some(first.as_str()));
        push(&work, "origin", &second, "parity-assets").unwrap();
        std::fs::write(&file, b"two").unwrap();
        let other = vec![("b/compare.png".to_string(), file.clone())];
        let (third, _) = commit_assets(&work, "origin", "parity-assets", "pr-1", &other, "m").unwrap();
        push(&work, "origin", &third, "parity-assets").unwrap();

        let tree = run(git(&work).args(["ls-tree", "-r", "--name-only", &third])).unwrap();
        assert_eq!(tree.lines().collect::<Vec<_>>(), vec!["pr-1/b/compare.png", "pr-2/a/compare.png"]);
        assert_eq!(run(git(&work).args(["show", &format!("{third}:pr-1/b/compare.png")])).unwrap(), "two");
        // The work tree and its index were not touched: no commits, nothing staged.
        assert!(run(git(&work).args(["status", "--porcelain"])).unwrap().is_empty());
        assert!(git(&work).args(["rev-parse", "--verify", "--quiet", "HEAD"]).output().is_ok_and(|o| !o.status.success()));
        let _ = std::fs::remove_dir_all(&root);
    }
}
