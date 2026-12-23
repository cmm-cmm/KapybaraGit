//! `kapygit update`: is a newer version out, and install it after a yes.

use kapygit_core::Error;
use kapygit_core::config::config_file;
use kapygit_core::git::runtime::{GitAvailability, git_problem_lines, probe_git};
use kapygit_core::t;
use kapygit_core::time::now_millis;
use kapygit_core::update::{self, Install, LastCheck, Method, Source};
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::time::Duration;

const RUNNING: &str = env!("CARGO_PKG_VERSION");

fn usage() -> String {
    t!(
        "kapygit update: kiểm tra bản mới, hỏi rồi cập nhật.\nkapygit update --check: chỉ kiểm tra, không đổi gì.\nkapygit update --yes: cập nhật không hỏi (cho script).\nMã thoát: 0 xong hoặc đã mới nhất, 1 lỗi, 2 sai tùy chọn hoặc cần bạn tự chạy lệnh."
    )
}

/// Returns the exit code.
pub fn run(argv: &[String]) -> i32 {
    let (mut check_only, mut yes, mut config) = (false, false, None::<PathBuf>);
    let mut args = argv.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--check" => check_only = true,
            "--yes" | "-y" => yes = true,
            "--color" | "--no-color" => {}
            "--lang" => {
                args.next();
            }
            "--config" => config = args.next().map(|value| crate::args_absolute(value)),
            "--help" | "-h" => {
                println!("{}", usage());
                return 0;
            }
            other => {
                eprintln!("{}\n\n{}", t!("Tùy chọn không hợp lệ: {0}", other), usage());
                return 2;
            }
        }
    }
    match update(check_only, yes, &config.unwrap_or_else(config_file)) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error}");
            1
        }
    }
}

fn update(check_only: bool, yes: bool, config: &std::path::Path) -> Result<i32, Error> {
    let problem = probe_git(Duration::from_secs(5));
    if !matches!(problem, GitAvailability::Ready(_)) {
        return Err(Error::Refused(git_problem_lines(&problem).join("\n")));
    }
    let install = Install::of_this_process()?;
    update::remove_leftovers(&install);
    let source = Source::for_process().ok_or_else(|| Error::refused("no update source in the test driver"))?;
    let latest = update::latest(&source)?;
    update::save_check(config, LastCheck { at_millis: now_millis(), latest });
    if !latest.is_newer_than(RUNNING) {
        println!("{}", t!("Kapybara Git {0} là bản mới nhất.", RUNNING));
        return Ok(0);
    }
    let plan = update::plan(install, latest, &source);
    println!("Kapybara Git {RUNNING} → {latest}");
    println!("{}", t!("Có gì mới: {0}", update::release_url(latest)));
    println!("{}", t!("Cách cài: {0} · {1}", plan.install.method.label(), plan.install.executable.display()));
    if !plan.automatic {
        println!();
        if !plan.command.is_empty() {
            println!("{}\n\n  {}\n", t!("Để cập nhật, chạy lệnh này trong terminal:"), plan.command);
        }
        if !plan.note.is_empty() {
            println!("{}", plan.note);
        }
        return Ok(if check_only { 0 } else { 2 });
    }
    println!(
        "{}",
        match plan.install.method {
            Method::Npm { .. } => t!("Sẽ chạy: {0}", plan.command),
            _ => t!("Sẽ tải: {0}", plan.command),
        }
    );
    if check_only {
        println!("{}", t!("Chạy kapygit update để cập nhật."));
        return Ok(0);
    }
    if !yes {
        if !std::io::stdin().is_terminal() {
            eprintln!("{}", t!("Không có terminal để hỏi. Thêm --yes để cập nhật luôn."));
            return Ok(2);
        }
        print!("\n{} ", t!("Cập nhật ngay? [y/N]"));
        let _ = std::io::stdout().flush();
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        if !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes" | "c" | "có") {
            println!("{}", t!("Đã bỏ qua, giữ bản {0}.", RUNNING));
            return Ok(0);
        }
    }
    update::apply(&plan, &source, &|step| println!("{step}"))?;
    println!("{}", t!("Đã cập nhật lên Kapybara Git {0}. Cấu hình và workspace giữ nguyên.", latest));
    println!("{}", t!("Phiên kapygit và máy chủ MCP đang mở dùng bản mới sau khi khởi động lại."));
    Ok(0)
}
