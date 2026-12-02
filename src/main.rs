//! Command line interface mirroring the stock-hots reference script.

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

use ashare_hots::client::HotRankClient;
use ashare_hots::config::load_sources_config;
use ashare_hots::config::platform_meta;
use ashare_hots::error::{Error, Result};
use ashare_hots::models::{HealthReport, HotRankSnapshot, PlatformResult, PlatformStatus};

/// Chinese status descriptions used by the plain text output.
const STATUS_ZH_DISABLED: &str = "已禁用";
const STATUS_ZH_EMPTY: &str = "解析为空";

/// Multi-platform A-share hot ranking aggregator.
#[derive(Debug, Parser)]
#[command(
    name = "ashare-hots",
    about = "多平台热门股票榜单聚合：综合排名、各平台 TOP 与失效自检"
)]
struct Cli {
    /// Write JSON output; omit the value or use `-` for stdout.
    #[arg(long, value_name = "FILE", num_args = 0..=1, default_missing_value = "-")]
    json: Option<String>,

    /// Number of entries kept in the consensus list.
    #[arg(long, default_value_t = 10)]
    top: i64,

    /// Per-request timeout in seconds.
    #[arg(long, default_value_t = 20.0)]
    timeout: f64,

    /// Path to sources.json.
    #[arg(long)]
    config: Option<PathBuf>,

    /// Run the data source self-check only, skipping the consensus ranking.
    #[arg(long)]
    check: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(&cli) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("ERROR {error}");
            ExitCode::from(1)
        }
    }
}

/// Execute one CLI invocation.
///
/// # Arguments
///
/// * `cli` - Parsed command line arguments.
///
/// # Returns
///
/// Process exit code, 1 when the self-check fails.
///
/// # Errors
///
/// Propagates configuration, argument, fetch and output errors.
fn run(cli: &Cli) -> Result<u8> {
    if cli.top < 1 {
        return Err(Error::InvalidArgument("top_n 必须为正整数".to_owned()));
    }

    let config = load_sources_config(cli.config.as_deref())?;
    let client = HotRankClient::builder()
        .config(config)
        .timeout(cli.timeout)
        .build();

    if cli.check {
        let report = client.check()?;
        print_health(&report);
        return Ok(u8::from(!report.healthy()));
    }

    let snapshot = client.snapshot(cli.top as usize, ashare_hots::DEFAULT_MIN_PLATFORMS, None)?;
    client.close();

    match cli.json.as_deref() {
        Some(target) => write_json(&snapshot.to_payload(), target)?,
        None => print_snapshot(&snapshot),
    }
    Ok(0)
}

/// Return the Chinese description of a platform status.
fn status_reason(result: &PlatformResult) -> String {
    match result.status {
        PlatformStatus::Disabled => STATUS_ZH_DISABLED.to_owned(),
        PlatformStatus::Empty => STATUS_ZH_EMPTY.to_owned(),
        _ => result.status_text(),
    }
}

/// Print the consensus ranking in the reference plain text layout.
fn print_snapshot(snapshot: &HotRankSnapshot) {
    println!(
        "综合前十（{}，上榜平台平均名次口径）",
        snapshot.snapshot_time_text()
    );
    for stock in &snapshot.top {
        let ranks = stock
            .ranks
            .iter()
            .map(|(key, rank)| match rank {
                Some(value) => format!("{}:{}", platform_meta(*key).label, value),
                None => format!("{}: -", platform_meta(*key).label),
            })
            .collect::<Vec<_>>()
            .join(" ");
        println!(
            "{:2}  {}  {}  {}",
            stock.rank,
            stock.name.as_deref().unwrap_or_default(),
            stock.code,
            ranks
        );
    }

    let unavailable = snapshot.unavailable();
    if !unavailable.is_empty() {
        let parts = unavailable
            .iter()
            .map(|result| format!("{}（{}）", result.label, status_reason(result)))
            .collect::<Vec<_>>()
            .join("、");
        println!("不可用平台：{parts}");
    }
    if snapshot.ok_platforms.len() < snapshot.min_platforms {
        println!(
            "警告：可用平台不足 {} 个，综合口径无候选；请检查 sources.json 或改走聚合页兜底路径。",
            snapshot.min_platforms
        );
    }
}

/// Print the self-check report in the reference plain text layout.
fn print_health(report: &HealthReport) {
    println!("配置来源：{}", report.config_source);
    for (key, result) in &report.platforms {
        let key_text = key.as_str();
        match result.status {
            PlatformStatus::Disabled => println!(
                "  {:<4} {:<6} DISABLED（已在配置中禁用）",
                key_text, result.label
            ),
            PlatformStatus::Ok => println!(
                "  {:<4} {:<6} OK      rows={}",
                key_text,
                result.label,
                result.stocks.len()
            ),
            PlatformStatus::Empty => println!(
                "  {:<4} {:<6} EMPTY   解析为空（疑似结构变动）",
                key_text, result.label
            ),
            PlatformStatus::Fail => println!(
                "  {:<4} {:<6} FAIL    {}",
                key_text,
                result.label,
                result.error.as_deref().unwrap_or_default()
            ),
        }
    }
    if report.aggregator_ok {
        println!("  agg  {:<6} OK", "聚合页");
    } else {
        println!(
            "  agg  {:<6} FAIL    {}",
            "聚合页",
            report.aggregator_error.as_deref().unwrap_or_default()
        );
    }
    println!(
        "自检结果：{}",
        if report.healthy() {
            "通过"
        } else {
            "存在失效源，docs 结论可能已过期"
        }
    );
}

/// Write the JSON payload to stdout or a file.
///
/// # Arguments
///
/// * `payload` - Snapshot payload.
/// * `target` - `-` for stdout, otherwise a file path.
///
/// # Errors
///
/// Returns [`Error::Io`] when the file cannot be written and
/// [`Error::InvalidJson`] when the payload cannot be serialised.
fn write_json(payload: &serde_json::Value, target: &str) -> Result<()> {
    let text = serde_json::to_string_pretty(payload).map_err(|_| Error::InvalidJson)?;
    if target == "-" {
        println!("{text}");
        return Ok(());
    }
    fs::write(target, format!("{text}\n"))?;
    println!("written: {target}");
    Ok(())
}
