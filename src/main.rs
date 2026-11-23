use anyhow::{Context, Result, ensure};
use clap::{Parser, ValueEnum};
use geoip_extract::rules::{Rule, apply, cancel_conflicts, parse_rule, push_rule};
use geoip_extract::{GeoIpList, Network, extract_entry};
use indicatif::{ProgressBar, ProgressStyle};
use prost::Message;
use std::{
    fs,
    io::{BufWriter, IsTerminal, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::NamedTempFile;

const DEFAULT_SOURCE: &str =
    "https://raw.githubusercontent.com/Loyalsoldier/geoip/release/geoip.dat";
const FALLBACK_SOURCE: &str = "https://cdn.jsdelivr.net/gh/Loyalsoldier/geoip@release/geoip.dat";
const DOWNLOAD_READ_TIMEOUT: Duration = Duration::from_secs(30);

// User-defined list: includes private and other special-use ranges.
const PRIVATE_V4: &[&str] = &[
    "0.0.0.0/8",
    "10.0.0.0/8",
    "100.64.0.0/10",
    "127.0.0.0/8",
    "169.254.0.0/16",
    "172.16.0.0/12",
    "192.0.0.0/24",
    "192.0.2.0/24",
    "192.31.196.0/24",
    "192.52.193.0/24",
    "192.88.99.0/24",
    "192.168.0.0/16",
    "198.18.0.0/15",
    "198.51.100.0/24",
    "203.0.113.0/24",
    "224.0.0.0/3",
];
const PRIVATE_V6: &[&str] = &[
    "::/127",
    "64:ff9b::/96",
    "64:ff9b:1::/48",
    "100::/64",
    "2001::/23",
    "2001:db8::/32",
    "2620:4f:8000::/48",
    "3fff::/20",
    "5f00::/16",
    "fc00::/7",
    "fe80::/10",
    "ff00::/8",
];

#[derive(Clone, Copy, ValueEnum)]
enum YesNo {
    No,
    Yes,
}

#[derive(Parser)]
#[command(
    version,
    about = "Export country CIDRs from V2Ray/Xray geoip.dat files",
    after_help = "Examples:\n  geoip-extract\n  geoip-extract --source geoip.dat --tags cn,hk,us\n  geoip-extract --source https://example.com/geoip.dat --tags cn --ipv4\n  geoip-extract --tags cn --whitelist-file allow.lst --blacklist-file deny.lst\n  geoip-extract --tags cn --template ros-v4.tpl,ros-v6.tpl --template-output ros-v4.rsc,ros-v6.rsc"
)]
struct Args {
    /// Local geoip.dat path or HTTP/HTTPS URL
    #[arg(
        long,
        default_value = DEFAULT_SOURCE,
        value_name = "PATH_OR_URL",
        help_heading = "Input"
    )]
    source: String,
    /// Base directory for all input and output paths
    ///
    /// Defaults to _work beside the executable. Relative data paths are resolved
    /// inside this directory, which is created automatically when missing.
    #[arg(long, value_name = "DIR", help_heading = "Input")]
    work_dir: Option<PathBuf>,
    /// Country codes/tags, comma-separated or repeated (case insensitive)
    #[arg(
        long,
        short = 't',
        default_value = "cn",
        value_delimiter = ',',
        value_name = "TAG,...",
        help_heading = "Selection"
    )]
    tags: Vec<String>,
    /// Export IPv4 (both families when neither -4 nor -6 is supplied)
    #[arg(short = '4', long, help_heading = "Selection")]
    ipv4: bool,
    /// Export IPv6
    #[arg(short = '6', long, help_heading = "Selection")]
    ipv6: bool,
    /// Prepend the built-in private/special-use CIDRs in fixed order
    #[arg(
        long,
        value_enum,
        default_value = "yes",
        help_heading = "Selection",
        long_help = "Prepend the built-in private/special-use CIDRs in fixed order.\n\nThe built-in list contains private, reserved, documentation, transition, and multicast ranges. Explicitly selecting the private database tag is independent of this option."
    )]
    include_private: YesNo,
    /// Add IP addresses or CIDRs to the output
    ///
    /// Accepts comma-separated values or repeated options. An entry already
    /// covered by the output is skipped.
    #[arg(
        long,
        value_delimiter = ',',
        value_name = "IP_OR_CIDR,...",
        help_heading = "CIDR rules"
    )]
    whitelist: Vec<String>,
    /// Read whitelist entries from files
    ///
    /// Files may mix IPv4 and IPv6 and contain blank lines, invalid entries,
    /// full-line comments, and trailing # comments.
    #[arg(
        long,
        value_delimiter = ',',
        value_name = "FILE,...",
        help_heading = "CIDR rules"
    )]
    whitelist_file: Vec<PathBuf>,
    /// Remove whole output CIDRs that overlap these addresses or CIDRs
    #[arg(
        long,
        value_delimiter = ',',
        value_name = "IP_OR_CIDR,...",
        help_heading = "CIDR rules"
    )]
    blacklist: Vec<String>,
    /// Read blacklist entries from files
    ///
    /// Matching output CIDRs are removed whole; they are not split around the
    /// blacklisted address or range.
    #[arg(
        long,
        value_delimiter = ',',
        value_name = "FILE,...",
        help_heading = "CIDR rules"
    )]
    blacklist_file: Vec<PathBuf>,
    /// Merge CIDRs without changing the covered address set
    #[arg(long, value_enum, default_value = "no", help_heading = "CIDR rules")]
    optimize: YesNo,
    /// IPv4 CIDR output file
    ///
    /// Defaults to <tags>.v4.lst for one tag or <tags>.v4.list for multiple tags.
    #[arg(long, value_name = "FILE", help_heading = "CIDR output")]
    ipv4_output: Option<PathBuf>,
    /// IPv6 CIDR output file
    ///
    /// Defaults to <tags>.v6.lst for one tag or <tags>.v6.list for multiple tags.
    #[arg(long, value_name = "FILE", help_heading = "CIDR output")]
    ipv6_output: Option<PathBuf>,
    /// Template files; each filename must identify v4 or v6
    ///
    /// Accepts comma-separated values or repeated options. Entries correspond
    /// by position to --template-output.
    #[arg(
        long,
        value_delimiter = ',',
        value_name = "FILE,...",
        help_heading = "Template output"
    )]
    template: Vec<PathBuf>,
    /// Output files corresponding to --template entries
    #[arg(
        long,
        value_delimiter = ',',
        value_name = "FILE,...",
        help_heading = "Template output"
    )]
    template_output: Vec<PathBuf>,
}

fn download_once(url: &str) -> Result<Vec<u8>> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("create download runtime")?
        .block_on(download_once_async(url))
}

async fn download_once_async(url: &str) -> Result<Vec<u8>> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(DOWNLOAD_READ_TIMEOUT)
        .timeout(Duration::from_secs(600))
        .user_agent(concat!("geoip-extract/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let mut response = client.get(url).send().await?.error_for_status()?;
    let total = response.content_length();
    let bar = if std::io::stderr().is_terminal() {
        match total {
            Some(n) => ProgressBar::new(n).with_style(ProgressStyle::with_template("{spinner:.green} [{bar:30.cyan/blue}] {bytes}/{total_bytes} {percent}% {bytes_per_sec} ETA {eta}")?),
            None => ProgressBar::new_spinner().with_style(ProgressStyle::with_template("{spinner:.green} {bytes} {bytes_per_sec} elapsed {elapsed}")?),
        }
    } else {
        eprintln!("Downloading geoip database...");
        ProgressBar::hidden()
    };
    bar.enable_steady_tick(Duration::from_millis(120));
    let result = async {
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            bytes.extend_from_slice(&chunk);
            bar.inc(chunk.len() as u64);
        }
        if let Some(total) = total {
            ensure!(bytes.len() as u64 == total, "incomplete download");
        }
        Ok::<_, anyhow::Error>(bytes)
    }
    .await;
    bar.finish_and_clear();
    let bytes = result?;
    eprintln!("Downloaded {} bytes", bytes.len());
    Ok(bytes)
}

fn retry_source(source: &str) -> &str {
    if source == DEFAULT_SOURCE {
        FALLBACK_SOURCE
    } else {
        source
    }
}

fn download(source: &str) -> Result<Vec<u8>> {
    match download_once(source) {
        Ok(bytes) => Ok(bytes),
        Err(first_error) => {
            let fallback = retry_source(source);
            eprintln!(
                "Warning: download from {source} failed: {first_error:#}. Retrying with {fallback}..."
            );
            download_once(fallback).context("download retry failed")
        }
    }
}

fn resolved(path: &Path) -> Result<PathBuf> {
    if path.exists() {
        return Ok(path.canonicalize()?);
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(parent
        .canonicalize()?
        .join(path.file_name().context("output needs a filename")?))
}

fn stage(path: &Path, networks: &[Network], bits: u8) -> Result<NamedTempFile> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary = NamedTempFile::new_in(parent)?;
    {
        let mut writer = BufWriter::new(temporary.as_file_mut());
        for network in networks {
            writeln!(writer, "{}", network.text(bits))?;
        }
        writer.flush()?;
    }
    temporary.as_file().sync_all()?;
    Ok(temporary)
}

fn work_path(work: &Path, path: &Path) -> Result<PathBuf> {
    let path = resolved(&work.join(path))?;
    ensure!(
        path.starts_with(work),
        "data path must stay inside work directory: {}",
        path.display()
    );
    Ok(path)
}

fn read_rules(work: &Path, inline: &[String], files: &[PathBuf]) -> Result<Vec<Rule>> {
    let mut rules = Vec::new();
    for value in inline {
        push_rule(&mut rules, value).with_context(|| format!("invalid list entry: {value}"))?;
    }
    for file in files {
        let path = work_path(work, file)?;
        let content =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        for line in content.lines() {
            push_rule(&mut rules, line)?;
        }
    }
    Ok(rules)
}

fn log_section(title: &str, lines: &[String]) {
    if !lines.is_empty() {
        eprintln!("\n{title}\n-----------");
        for line in lines {
            eprintln!("{line}");
        }
    }
}

fn template_family(path: &Path) -> Result<usize> {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .context("template filename must be UTF-8")?
        .to_ascii_lowercase();
    let tokens: Vec<_> = name.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let v4 = tokens.iter().any(|s| matches!(*s, "v4" | "ipv4"));
    let v6 = tokens.iter().any(|s| matches!(*s, "v6" | "ipv6"));
    ensure!(
        v4 != v6,
        "template filename must contain exactly one v4/v6 token: {}",
        path.display()
    );
    Ok(if v4 { 0 } else { 1 })
}

fn run(args: Args) -> Result<()> {
    let work = match &args.work_dir {
        Some(path) => path.clone(),
        None => std::env::current_exe()?
            .parent()
            .context("executable has no parent")?
            .join("_work"),
    };
    fs::create_dir_all(&work)
        .with_context(|| format!("cannot create work directory {}", work.display()))?;
    let work = work.canonicalize()?;
    ensure!(
        args.template.len() == args.template_output.len(),
        "--template and --template-output must have equal counts"
    );
    let has_lists = !args.whitelist.is_empty()
        || !args.blacklist.is_empty()
        || !args.whitelist_file.is_empty()
        || !args.blacklist_file.is_empty();
    let mut white = read_rules(&work, &args.whitelist, &args.whitelist_file)?;
    let mut black = read_rules(&work, &args.blacklist, &args.blacklist_file)?;
    let conflict_logs = cancel_conflicts(&mut white, &mut black);

    let mut codes = Vec::new();
    for value in &args.tags {
        let code = value.trim().to_ascii_lowercase();
        ensure!(
            !code.is_empty()
                && code
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "invalid country/tag: use letters, digits, '-' or '_'"
        );
        if !codes.contains(&code) {
            codes.push(code);
        }
    }
    if codes.iter().any(|code| code == "private") && matches!(args.include_private, YesNo::No) {
        eprintln!(
            "Warning: --tags includes 'private'; its database CIDRs will still be exported. --include-private no only disables the built-in private CIDRs."
        );
    }
    let stem = codes.join("-");
    let extension = if codes.len() > 1 { "list" } else { "lst" };
    let both = !args.ipv4 && !args.ipv6;
    let use4 = both || args.ipv4;
    let use6 = both || args.ipv6;
    ensure!(
        use4 || args.ipv4_output.is_none(),
        "--ipv4-output requires IPv4 export"
    );
    ensure!(
        use6 || args.ipv6_output.is_none(),
        "--ipv6-output requires IPv6 export"
    );
    let path4 = args
        .ipv4_output
        .unwrap_or_else(|| format!("{stem}.v4.{extension}").into());
    let path6 = args
        .ipv6_output
        .unwrap_or_else(|| format!("{stem}.v6.{extension}").into());
    let path4 = if use4 {
        work_path(&work, &path4)?
    } else {
        path4
    };
    let path6 = if use6 {
        work_path(&work, &path6)?
    } else {
        path6
    };
    let mut destinations = Vec::new();
    for (enabled, path) in [(use4, &path4), (use6, &path6)] {
        if enabled {
            ensure!(!path.is_dir(), "output is a directory: {}", path.display());
            destinations.push(resolved(path)?);
        }
    }
    ensure!(
        destinations.len() < 2 || destinations[0] != destinations[1],
        "IPv4 and IPv6 output paths must differ"
    );
    let template_paths = args
        .template
        .iter()
        .map(|p| work_path(&work, p))
        .collect::<Result<Vec<_>>>()?;
    let template_outputs = args
        .template_output
        .iter()
        .map(|p| work_path(&work, p))
        .collect::<Result<Vec<_>>>()?;
    for path in &template_outputs {
        ensure!(
            !path.is_dir(),
            "template output is a directory: {}",
            path.display()
        );
        ensure!(
            !destinations.contains(path),
            "duplicate output path: {}",
            path.display()
        );
        destinations.push(path.clone());
    }
    for path in &template_paths {
        ensure!(
            !destinations.contains(path),
            "output must not overwrite template: {}",
            path.display()
        );
    }
    let remote = args.source.to_ascii_lowercase().starts_with("http://")
        || args.source.to_ascii_lowercase().starts_with("https://");
    let input = work_path(
        &work,
        if remote {
            Path::new("geoip.dat")
        } else {
            Path::new(&args.source)
        },
    )?;
    ensure!(
        !destinations.contains(&input),
        "output must not overwrite input/download file"
    );
    ensure!(
        !remote || !template_paths.contains(&input),
        "download must not overwrite template"
    );
    for file in args.whitelist_file.iter().chain(&args.blacklist_file) {
        let source = work_path(&work, file)?;
        ensure!(
            !destinations.contains(&source),
            "output must not overwrite list file"
        );
        ensure!(
            !remote || source != input,
            "download must not overwrite list file"
        );
    }
    let bytes = if remote {
        download(&args.source).context("download failed")?
    } else {
        fs::read(&input).with_context(|| format!("cannot read input file {}", input.display()))?
    };
    let list = GeoIpList::decode(bytes.as_slice()).context("cannot decode geoip database")?;
    let (mut v4, mut v6) = (Vec::new(), Vec::new());
    let (mut counts4, mut counts6) = (Vec::new(), Vec::new());
    for code in &codes {
        let (mut entry4, mut entry6) =
            extract_entry(&list, code).context("cannot extract geoip database")?;
        counts4.push(format!("{code}: {}", entry4.len()));
        counts6.push(format!("{code}: {}", entry6.len()));
        v4.append(&mut entry4);
        v6.append(&mut entry6);
    }
    let optimize = matches!(args.optimize, YesNo::Yes);
    let mut staged = Vec::new();
    let mut final_comments: [Vec<String>; 2] = [Vec::new(), Vec::new()];
    let mut final_items: [Vec<String>; 2] = [Vec::new(), Vec::new()];
    let mut template_results = [
        "Total: 0 (disabled)".to_string(),
        "Total: 0 (disabled)".to_string(),
    ];
    let (mut white_logs, mut black_logs) = (Vec::new(), Vec::new());
    for (enabled, path, networks, bits, counts) in [
        (use4, path4, v4, 32, counts4),
        (use6, path6, v6, 128, counts6),
    ] {
        if !enabled {
            continue;
        }
        let private: &[&str] = if matches!(args.include_private, YesNo::Yes) {
            if bits == 32 { PRIVATE_V4 } else { PRIVATE_V6 }
        } else {
            &[]
        };
        let private = private
            .iter()
            .map(|s| parse_rule(s).map(|r| r.network))
            .collect::<Result<Vec<_>>>()?;
        let output = apply(networks, private, &white, &black, bits, optimize);
        white_logs.extend(output.white_logs);
        black_logs.extend(output.black_logs);
        let temporary = stage(&path, &output.networks, bits)
            .with_context(|| format!("cannot stage {}", path.display()))?;
        let total = output.networks.len();
        let name = path.strip_prefix(&work).unwrap_or(&path).display();
        let summary = if codes.len() > 1 || has_lists {
            let mut details = counts.join(" ");
            if optimize || has_lists {
                details.push_str(&format!("; database: {}", output.database));
            }
            if has_lists {
                details.push_str(&format!(
                    "; white-list: {} black-list: {}",
                    output.added, output.removed
                ));
            }
            if output.private > 0 {
                details.push_str(&format!("; with {} private CIDRs", output.private));
            }
            format!("{name} -> {total} ({details})")
        } else if output.private == 0 {
            format!("{name}: {total}")
        } else {
            format!(
                "{name}: {total} (database {} with {} private CIDRs)",
                output.database, output.private
            )
        };
        let family = if bits == 32 { 0 } else { 1 };
        final_comments[family] = output.comments;
        final_items[family] = output.networks.iter().map(|n| n.text(bits)).collect();
        let result = summary
            .strip_prefix(&format!("{name} -> "))
            .or_else(|| summary.strip_prefix(&format!("{name}: ")))
            .context("invalid summary")?;
        template_results[family] = format!("Total: {result}");
        staged.push((temporary, path, summary));
    }
    let now = chrono::Local::now();
    let date = now.format("%Y-%m-%d %H:%M:%S").to_string();
    let timestamp = now.timestamp().to_string();
    let variables = geoip_extract::template::Variables {
        tags: &stem,
        date: &date,
        timestamp: &timestamp,
        result_v4: &template_results[0],
        result_v6: &template_results[1],
    };
    let mut custom_staged = Vec::new();
    let mut template_warnings = Vec::new();
    for (template, output) in template_paths.iter().zip(&template_outputs) {
        let family = template_family(template)?;
        ensure!(
            if family == 0 { use4 } else { use6 },
            "template requires disabled address family: {}",
            template.display()
        );
        let input = fs::read_to_string(template)
            .with_context(|| format!("cannot read template {}", template.display()))?;
        let rendered = geoip_extract::template::render_report(
            &input,
            &final_items[family],
            &final_comments[family],
            &variables,
        )
        .with_context(|| format!("invalid template {}", template.display()))?;
        let mut temporary =
            NamedTempFile::new_in(output.parent().context("template output has no parent")?)?;
        template_warnings.extend(
            rendered
                .warnings
                .iter()
                .map(|message| format!("Warning: {}: {message}", template.display())),
        );
        temporary.write_all(rendered.text.as_bytes())?;
        temporary.as_file().sync_all()?;
        custom_staged.push((temporary, output));
    }
    // Cache only successfully parsed downloads, after all output staging succeeds.
    if remote {
        let mut temporary = NamedTempFile::new_in(&work)?;
        temporary.write_all(&bytes)?;
        temporary.as_file().sync_all()?;
        temporary
            .persist(&input)
            .context("cannot save downloaded geoip.dat")?;
    }
    for (temporary, path, summary) in staged {
        temporary
            .persist(&path)
            .with_context(|| format!("cannot replace {}", path.display()))?;
        eprintln!("{summary}");
    }
    for (temporary, path) in custom_staged {
        temporary
            .persist(path)
            .with_context(|| format!("cannot replace {}", path.display()))?;
    }
    if !template_warnings.is_empty() {
        eprintln!();
        for warning in template_warnings {
            eprintln!("{warning}");
        }
    }
    log_section("white-list、black-list conflict", &conflict_logs);
    log_section("white-list:", &white_logs);
    log_section("black-list:", &black_logs);
    Ok(())
}

fn main() {
    if let Err(error) = run(Args::parse()) {
        eprintln!("Error: {error:#}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_source_uses_jsdelivr_fallback() {
        assert_eq!(
            retry_source(DEFAULT_SOURCE),
            "https://cdn.jsdelivr.net/gh/Loyalsoldier/geoip@release/geoip.dat"
        );
        assert_eq!(
            retry_source("https://example.com/custom.dat"),
            "https://example.com/custom.dat"
        );
        assert_eq!(DOWNLOAD_READ_TIMEOUT, Duration::from_secs(30));
    }
}
