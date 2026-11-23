use geoip_extract::{Cidr, GeoIp, GeoIpList, Network, extract, prepare};
use prost::Message;
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    process::Command,
    thread,
};

fn fixture() -> Vec<u8> {
    GeoIpList {
        entry: vec![GeoIp {
            country_code: "CN".into(),
            inverse_match: false,
            cidr: vec![
                Cidr {
                    ip: vec![192, 0, 2, 128],
                    prefix: 25,
                },
                Cidr {
                    ip: vec![192, 0, 2, 1],
                    prefix: 25,
                },
                Cidr {
                    ip: vec![0; 16],
                    prefix: 0,
                },
            ],
        }],
    }
    .encode_to_vec()
}

fn command(directory: &std::path::Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_geoip-extract"));
    cmd.current_dir(directory)
        .args(["--work-dir", ".", "--source", "geoip.dat"]);
    cmd
}

fn command_with_source(directory: &std::path::Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_geoip-extract"));
    cmd.current_dir(directory).args(["--work-dir", "."]);
    cmd
}

#[test]
fn help_documents_current_interface_and_old_options_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let help = command_with_source(dir.path())
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    let help = String::from_utf8(help.stdout).unwrap();
    for text in [
        "Input:",
        "Selection:",
        "CIDR rules:",
        "CIDR output:",
        "Template output:",
        "Examples:",
        "--source <PATH_OR_URL>",
        "-t, --tags <TAG,...>",
        "--whitelist-file <FILE,...>",
        "--blacklist-file <FILE,...>",
        "--ipv4-output <FILE>",
        "--template-output <FILE,...>",
    ] {
        assert!(help.contains(text), "missing help text: {text}");
    }
    assert!(help.contains(
        "[default: https://raw.githubusercontent.com/Loyalsoldier/geoip/release/geoip.dat]"
    ));
    for old in [
        "--file",
        "--iso-code",
        "--v4-file",
        "--v6-file",
        "--white-list",
        "--white-list-file",
        "--black-list",
        "--black-list-file",
        "--custome-file-templates",
        "--custome-file-output",
        "--private",
    ] {
        let output = command_with_source(dir.path())
            .args([old, "x"])
            .output()
            .unwrap();
        assert!(!output.status.success(), "old option still accepted: {old}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("unexpected argument"),
            "old option was not rejected as unknown: {old}"
        );
    }
    let output = command_with_source(dir.path())
        .args(["-c", "cn"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unexpected argument"));
}

#[test]
fn defaults_and_single_family() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("geoip.dat"), fixture()).unwrap();
    assert!(
        command(dir.path())
            .args(["--include-private", "no"])
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("cn.v4.lst")).unwrap(),
        "192.0.2.0/25\n192.0.2.128/25\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("cn.v6.lst")).unwrap(),
        "::/0\n"
    );
    fs::remove_file(dir.path().join("cn.v6.lst")).unwrap();
    assert!(
        command(dir.path())
            .args([
                "-4",
                "--tags",
                "CN",
                "--optimize",
                "yes",
                "--include-private",
                "no"
            ])
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("cn.v4.lst")).unwrap(),
        "192.0.2.0/24\n"
    );
    assert!(!dir.path().join("cn.v6.lst").exists());
}

#[test]
fn errors_preserve_existing_outputs() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("geoip.dat"), fixture()).unwrap();
    fs::write(dir.path().join("cn.v4.lst"), "original").unwrap();
    for args in [
        vec!["--tags", "missing"],
        vec!["--ipv6-output", "cn.v4.lst"],
        vec!["--ipv4-output", "geoip.dat"],
        vec!["--ipv6-output", "absent/out"],
    ] {
        assert!(
            !command(dir.path())
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("cn.v4.lst")).unwrap(),
            "original"
        );
    }
    fs::write(dir.path().join("geoip.dat"), b"invalid").unwrap();
    assert!(!command(dir.path()).output().unwrap().status.success());
    assert_eq!(
        fs::read_to_string(dir.path().join("cn.v4.lst")).unwrap(),
        "original"
    );
}

#[test]
fn http_known_unknown_length_and_failure() {
    for mode in 0..3 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/geoip.dat", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0; 4096];
            let mut request = Vec::new();
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buffer).unwrap();
                assert!(n > 0, "request ended before headers");
                request.extend_from_slice(&buffer[..n]);
            }
            let body = fixture();
            let header = match mode {
                0 => format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                ),
                1 => "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".into(),
                _ => "HTTP/1.1 500 Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
            };
            stream.write_all(header.as_bytes()).unwrap();
            if mode < 2 {
                stream.write_all(&body).unwrap();
            }
        });
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("cn.v4.lst"), "original").unwrap();
        fs::write(dir.path().join("geoip.dat"), "old cache").unwrap();
        let result = command_with_source(dir.path())
            .args(["--source", &url])
            .output()
            .unwrap();
        server.join().unwrap();
        assert_eq!(
            result.status.success(),
            mode < 2,
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        if mode < 2 {
            assert_eq!(fs::read(dir.path().join("geoip.dat")).unwrap(), fixture());
        } else {
            assert_eq!(
                fs::read_to_string(dir.path().join("geoip.dat")).unwrap(),
                "old cache"
            );
        }
        if mode == 2 {
            assert_eq!(
                fs::read_to_string(dir.path().join("cn.v4.lst")).unwrap(),
                "original"
            );
        }
    }
}

#[test]
fn failed_download_is_retried_once() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/geoip.dat", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        for attempt in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0; 4096];
            let mut request = Vec::new();
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buffer).unwrap();
                assert!(n > 0, "request ended before headers");
                request.extend_from_slice(&buffer[..n]);
            }
            if attempt == 0 {
                stream
                    .write_all(
                        b"HTTP/1.1 503 Retry\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .unwrap();
            } else {
                let body = fixture();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .unwrap();
                stream.write_all(&body).unwrap();
            }
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let result = command_with_source(dir.path())
        .args(["--source", &url, "--include-private", "no"])
        .output()
        .unwrap();
    server.join().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert_eq!(stderr.matches("Retrying with").count(), 1);
    assert_eq!(
        fs::read_to_string(dir.path().join("cn.v4.lst")).unwrap(),
        "192.0.2.0/25\n192.0.2.128/25\n"
    );
}

#[test]
fn malformed_and_inverse_records_are_rejected() {
    let mut list = GeoIpList::decode(fixture().as_slice()).unwrap();
    list.entry[0].inverse_match = true;
    assert!(extract(&list.encode_to_vec(), "cn").is_err());
    list.entry[0].inverse_match = false;
    list.entry[0].cidr[0].prefix = 33;
    assert!(extract(&list.encode_to_vec(), "cn").is_err());
    list.entry[0].cidr[0].prefix = 24;
    list.entry[0].cidr[0].ip = vec![1, 2, 3];
    assert!(extract(&list.encode_to_vec(), "cn").is_err());
}

#[test]
fn collapse_boundaries_and_recursive_merges() {
    for bits in [32, 128] {
        let ns = (0..256)
            .rev()
            .map(|address| Network {
                address,
                prefix: bits,
            })
            .collect();
        assert_eq!(
            prepare(ns, bits, true),
            vec![Network {
                address: 0,
                prefix: bits - 8
            }]
        );
        let high = if bits == 32 {
            u32::MAX as u128
        } else {
            u128::MAX
        };
        assert_eq!(
            prepare(
                vec![
                    Network {
                        address: high,
                        prefix: bits
                    },
                    Network {
                        address: 0,
                        prefix: 0
                    }
                ],
                bits,
                true
            ),
            vec![Network {
                address: 0,
                prefix: 0
            }]
        );
        assert_eq!(
            prepare(
                vec![Network {
                    address: high,
                    prefix: bits
                }],
                bits,
                true
            )
            .len(),
            1
        );
        assert_eq!(
            prepare(
                vec![
                    Network {
                        address: 1 << (bits - 1),
                        prefix: 1
                    },
                    Network {
                        address: 0,
                        prefix: 1
                    }
                ],
                bits,
                true
            ),
            vec![Network {
                address: 0,
                prefix: 0
            }]
        );
    }
}

#[test]
fn optimization_preserves_address_sets_and_is_idempotent() {
    let mut seed = 17u64;
    for bits in [32, 128] {
        for _ in 0..100 {
            let mut input = Vec::new();
            let mut expected = [false; 256];
            for _ in 0..50 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let host_bits = ((seed >> 32) % 9) as u8;
                let size = 1usize << host_bits;
                let start = (seed as usize & 255) & !(size - 1);
                expected[start..start + size].fill(true);
                input.push(Network {
                    address: start as u128,
                    prefix: bits - host_bits,
                });
            }
            let output = prepare(input, bits, true);
            let mut actual = [false; 256];
            for n in &output {
                let start = n.address as usize;
                actual[start..start + (1 << (bits - n.prefix))].fill(true);
            }
            assert_eq!(actual, expected);
            assert!(output.is_sorted());
            assert_eq!(prepare(output.clone(), bits, true), output);
        }
    }
}

#[test]
fn private_prefixes_and_tag_forms() {
    let v4 = "0.0.0.0/8\n10.0.0.0/8\n100.64.0.0/10\n127.0.0.0/8\n169.254.0.0/16\n172.16.0.0/12\n192.0.0.0/24\n192.0.2.0/24\n192.31.196.0/24\n192.52.193.0/24\n192.88.99.0/24\n192.168.0.0/16\n198.18.0.0/15\n198.51.100.0/24\n203.0.113.0/24\n224.0.0.0/3\n";
    let v6 = "::/127\n64:ff9b::/96\n64:ff9b:1::/48\n100::/64\n2001::/23\n2001:db8::/32\n2620:4f:8000::/48\n3fff::/20\n5f00::/16\nfc00::/7\nfe80::/10\nff00::/8\n";
    for tag_option in ["--tags", "-t"] {
        for optimize in ["yes", "no"] {
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join("geoip.dat"), fixture()).unwrap();
            assert!(
                command(dir.path())
                    .args([
                        tag_option,
                        "CN",
                        "--include-private",
                        "yes",
                        "--optimize",
                        optimize
                    ])
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
            let suffix = if optimize == "yes" {
                "192.0.2.0/24\n"
            } else {
                "192.0.2.0/25\n192.0.2.128/25\n"
            };
            assert_eq!(
                fs::read_to_string(dir.path().join("cn.v4.lst")).unwrap(),
                if optimize == "yes" {
                    v4.to_string()
                } else {
                    format!("{v4}{suffix}")
                }
            );
            assert_eq!(
                fs::read_to_string(dir.path().join("cn.v6.lst")).unwrap(),
                if optimize == "yes" {
                    "::/0\n".to_string()
                } else {
                    format!("{v6}::/0\n")
                }
            );
            fs::remove_file(dir.path().join("cn.v4.lst")).unwrap();
            assert!(
                command(dir.path())
                    .args([tag_option, "cn", "-6", "--include-private", "no"])
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
            assert!(!dir.path().join("cn.v4.lst").exists());
            assert_eq!(
                fs::read_to_string(dir.path().join("cn.v6.lst")).unwrap(),
                "::/0\n"
            );
            assert!(
                command(dir.path())
                    .args(["-6", "--include-private", "yes"])
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
            assert!(!dir.path().join("cn.v4.lst").exists());
            assert_eq!(
                fs::read_to_string(dir.path().join("cn.v6.lst")).unwrap(),
                format!("{v6}::/0\n")
            );
        }
    }
}

#[test]
fn default_private_and_concise_summaries() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("geoip.dat"), fixture()).unwrap();
    let result = command(dir.path()).output().unwrap();
    assert!(result.status.success());
    assert_eq!(
        String::from_utf8(result.stderr).unwrap(),
        "cn.v4.lst: 18 (database 2 with 16 private CIDRs)\ncn.v6.lst: 13 (database 1 with 12 private CIDRs)\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("cn.v4.lst"))
            .unwrap()
            .lines()
            .count(),
        18
    );
    let result = command(dir.path())
        .args(["--include-private", "no"])
        .output()
        .unwrap();
    assert!(result.status.success());
    assert_eq!(
        String::from_utf8(result.stderr).unwrap(),
        "cn.v4.lst: 2\ncn.v6.lst: 1\n"
    );
}

#[test]
fn multiple_tags_merge_name_counts_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    let mut list = GeoIpList::decode(fixture().as_slice()).unwrap();
    for (code, ip) in [("HK", vec![192, 0, 2, 0]), ("US", vec![8, 8, 8, 0])] {
        list.entry.push(GeoIp {
            country_code: code.into(),
            inverse_match: false,
            cidr: vec![Cidr { ip, prefix: 24 }],
        });
    }
    fs::write(dir.path().join("geoip.dat"), list.encode_to_vec()).unwrap();
    let result = command(dir.path())
        .args([
            "--tags",
            "CN,hk",
            "--tags",
            "us,cn",
            "--include-private",
            "no",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        String::from_utf8(result.stderr).unwrap(),
        "cn-hk-us.v4.list -> 4 (cn: 2 hk: 1 us: 1)\ncn-hk-us.v6.list -> 1 (cn: 1 hk: 0 us: 0)\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("cn-hk-us.v4.list")).unwrap(),
        "8.8.8.0/24\n192.0.2.0/24\n192.0.2.0/25\n192.0.2.128/25\n"
    );
    let result = command(dir.path())
        .args([
            "--tags",
            "cn,hk,us",
            "--optimize",
            "yes",
            "-4",
            "--ipv4-output",
            "custom.lst",
        ])
        .output()
        .unwrap();
    assert!(result.status.success());
    assert_eq!(
        String::from_utf8(result.stderr).unwrap(),
        "custom.lst -> 17 (cn: 2 hk: 1 us: 1; database: 1; with 16 private CIDRs)\n"
    );
    let content = fs::read_to_string(dir.path().join("custom.lst")).unwrap();
    assert_eq!(content.lines().count(), 17);
    assert!(content.ends_with("8.8.8.0/24\n"));
    for tags in ["cn,missing", "cn,,us"] {
        let result = command(dir.path())
            .args(["-t", tags, "-4", "--ipv4-output", "custom.lst"])
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert_eq!(
            fs::read_to_string(dir.path().join("custom.lst")).unwrap(),
            content
        );
    }
}

#[test]
fn explicit_private_tag_takes_precedence_over_disabled_private_option() {
    let dir = tempfile::tempdir().unwrap();
    let mut list = GeoIpList::decode(fixture().as_slice()).unwrap();
    list.entry.push(GeoIp {
        country_code: "PRIVATE".into(),
        inverse_match: false,
        cidr: vec![
            Cidr {
                ip: vec![10, 0, 0, 0],
                prefix: 8,
            },
            Cidr {
                ip: std::net::Ipv6Addr::LOCALHOST.octets().to_vec(),
                prefix: 128,
            },
        ],
    });
    fs::write(dir.path().join("geoip.dat"), list.encode_to_vec()).unwrap();
    for option in ["--include-private"] {
        for tags in ["PrIvAtE", "cn,PRIVATE"] {
            let result = command(dir.path())
                .args(["-t", tags, option, "no"])
                .output()
                .unwrap();
            assert!(result.status.success());
            let stderr = String::from_utf8(result.stderr).unwrap();
            assert_eq!(stderr.matches("Warning:").count(), 1);
            assert!(stderr.contains("database CIDRs will still be exported"));
            let (stem, ext) = if tags.contains(',') {
                ("cn-private", "list")
            } else {
                ("private", "lst")
            };
            let v4 = fs::read_to_string(dir.path().join(format!("{stem}.v4.{ext}"))).unwrap();
            let v6 = fs::read_to_string(dir.path().join(format!("{stem}.v6.{ext}"))).unwrap();
            assert!(v4.lines().any(|line| line == "10.0.0.0/8"));
            assert!(v6.lines().any(|line| line == "::1/128"));
            assert!(!v4.lines().any(|line| line == "0.0.0.0/8"));
            assert!(!v6.lines().any(|line| line == "fc00::/7"));
        }
        let result = command(dir.path())
            .args(["-t", "cn", option, "no"])
            .output()
            .unwrap();
        assert!(result.status.success());
        assert!(
            !String::from_utf8(result.stderr)
                .unwrap()
                .contains("Warning:")
        );
    }
}

#[test]
fn work_directory_default_is_beside_executable() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("geoip-extract");
    fs::copy(env!("CARGO_BIN_EXE_geoip-extract"), &bin).unwrap();
    let work = dir.path().join("_work");
    fs::create_dir(&work).unwrap();
    fs::write(work.join("geoip.dat"), fixture()).unwrap();
    let unrelated = tempfile::tempdir().unwrap();
    let output = Command::new(bin)
        .args(["--source", "geoip.dat"])
        .current_dir(unrelated.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(work.join("cn.v4.lst").exists());
    assert!(work.join("cn.v6.lst").exists());
    assert!(!unrelated.path().join("cn.v4.lst").exists());
}

#[test]
fn lists_from_files_mixed_families_stats_and_protected_paths() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("geoip.dat"), fixture()).unwrap();
    fs::write(
        dir.path().join("white.lst"),
        "# test\n\n1.1.1.1\n192.0.2.1\n2001:db8::1 # IPv6\n",
    )
    .unwrap();
    fs::write(dir.path().join("black.lst"), "192.0.2.130\n").unwrap();
    let result = command(dir.path())
        .args([
            "--whitelist-file",
            "white.lst",
            "--blacklist-file",
            "black.lst",
            "--include-private",
            "no",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let logs = String::from_utf8(result.stderr).unwrap();
    assert!(logs.contains("192.0.2.1 @192.0.2.0/25 SKIP"));
    assert!(logs.contains("192.0.2.130 @192.0.2.128/25 REMOVE"));
    assert!(logs.contains("white-list: 1 black-list: 1"));
    assert_eq!(
        fs::read_to_string(dir.path().join("cn.v4.lst")).unwrap(),
        "1.1.1.1/32\n192.0.2.0/25\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("cn.v6.lst")).unwrap(),
        "::/0\n"
    );
    for args in [
        vec![
            "--whitelist-file",
            "white.lst",
            "--ipv4-output",
            "white.lst",
        ],
        vec!["--ipv4-output", "../escape.lst"],
    ] {
        assert!(
            !command(dir.path())
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    assert!(
        fs::read_to_string(dir.path().join("white.lst"))
            .unwrap()
            .starts_with("# test")
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("cn.v4.lst")).unwrap(),
        "1.1.1.1/32\n192.0.2.0/25\n"
    );
}

#[test]
fn cli_conflict_cancels_and_black_can_remove_private() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("geoip.dat"), fixture()).unwrap();
    let output = command(dir.path())
        .args([
            "--whitelist",
            "192.0.2.1",
            "--blacklist",
            "192.0.2.0/24,10.1.1.1",
            "-4",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let logs = String::from_utf8(output.stderr).unwrap();
    assert!(logs.contains("192.0.2.1 (white) @192.0.2.0/24 (black) SKIP"));
    assert!(logs.contains("10.1.1.1 @10.0.0.0/8 REMOVE"));
    let text = fs::read_to_string(dir.path().join("cn.v4.lst")).unwrap();
    assert!(!text.lines().any(|s| s == "10.0.0.0/8"));
    assert!(text.lines().any(|s| s == "192.0.2.0/25"));
    assert!(!dir.path().join("cn.v6.lst").exists());
}

#[test]
fn summaries_precede_log_groups_with_blank_lines() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("geoip.dat"), fixture()).unwrap();
    let result = command(dir.path())
        .args([
            "--include-private",
            "no",
            "--whitelist",
            "114.114.0.0/16,192.0.2.1",
            "--blacklist",
            "114.114.114.114,192.0.2.130",
        ])
        .output()
        .unwrap();
    assert!(result.status.success());
    assert_eq!(
        String::from_utf8(result.stderr).unwrap(),
        "cn.v4.lst -> 1 (cn: 2; database: 1; white-list: 0 black-list: 1)\ncn.v6.lst -> 1 (cn: 1; database: 1; white-list: 0 black-list: 0)\n\nwhite-list、black-list conflict\n-----------\n114.114.0.0/16 (white) @114.114.114.114 (black) SKIP\n\nwhite-list:\n-----------\n192.0.2.1 @192.0.2.0/25 SKIP\n\nblack-list:\n-----------\n192.0.2.130 @192.0.2.128/25 REMOVE\n"
    );
}

#[test]
fn paired_templates_use_final_lists_and_shared_summary() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("geoip.dat"), fixture()).unwrap();
    let template = "# <!-- $geoip-extract-date -->\n# <!-- $geoip-extract-timestamp -->\n# <!-- $geoip-extract-result-v4 -->\n# <!-- $geoip-extract-result-v6 -->\n<!-- geoip-extract-loop-begin -->\nadd address=<!-- $geoip-extract-item --> list=cn\n<!-- geoip-extract-loop-end -->\n";
    for name in ["ros-v4.tpl", "ros-v6.tpl", "another-v4.tpl"] {
        fs::write(dir.path().join(name), template).unwrap();
    }
    let result = command(dir.path())
        .args([
            "--include-private",
            "no",
            "--whitelist",
            "1.1.1.1",
            "--blacklist",
            "192.0.2.130",
            "--optimize",
            "yes",
            "--template",
            "ros-v6.tpl,ros-v4.tpl,another-v4.tpl",
            "--template-output",
            "six.rsc,four.rsc,other.rsc",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let v4 = fs::read_to_string(dir.path().join("four.rsc")).unwrap();
    let v6 = fs::read_to_string(dir.path().join("six.rsc")).unwrap();
    assert_eq!(
        v4,
        fs::read_to_string(dir.path().join("other.rsc")).unwrap()
    );
    assert_eq!(v4.lines().next().unwrap().len(), 21);
    let timestamp: i64 = v4
        .lines()
        .nth(1)
        .unwrap()
        .trim_start_matches("# ")
        .parse()
        .unwrap();
    assert!((chrono::Local::now().timestamp() - timestamp).abs() < 30);
    assert!(v4.contains("# Total: 2 (cn: 2; database: 1; white-list: 1 black-list: 1)\n"));
    assert!(v4.ends_with("add address=1.1.1.1/32 list=cn\nadd address=192.0.2.0/25 list=cn\n"));
    assert!(v6.ends_with("add address=::/0 list=cn\n"));
    assert!(!v4.contains("<!--"));
}

#[test]
fn template_errors_leave_all_existing_outputs_untouched() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("geoip.dat"), fixture()).unwrap();
    for name in ["cn.v4.lst", "cn.v6.lst", "out.rsc"] {
        fs::write(dir.path().join(name), "old").unwrap();
    }
    fs::write(
        dir.path().join("ros-v4.tpl"),
        "<!-- geoip-extract-loop-begin -->",
    )
    .unwrap();
    fs::write(dir.path().join("ros.tpl"), "text").unwrap();
    fs::write(dir.path().join("ros-v6.tpl"), "text").unwrap();
    let cases = [
        vec!["--template", "ros-v4.tpl"],
        vec!["--template-output", "out.rsc"],
        vec!["--template", "ros-v4.tpl", "--template-output", "out.rsc"],
        vec!["--template", "ros.tpl", "--template-output", "out.rsc"],
        vec![
            "--template",
            "ros-v6.tpl",
            "--template-output",
            "out.rsc",
            "-4",
        ],
        vec!["--template", "ros-v6.tpl", "--template-output", "geoip.dat"],
        vec!["--template", "ros-v6.tpl", "--template-output", "cn.v4.lst"],
        vec![
            "--template",
            "ros-v6.tpl",
            "--template-output",
            "ros-v6.tpl",
        ],
        vec![
            "--template",
            "ros-v6.tpl,ros-v6.tpl",
            "--template-output",
            "out.rsc,out.rsc",
        ],
    ];
    for args in cases {
        let result = command(dir.path()).args(&args).output().unwrap();
        assert!(!result.status.success(), "{args:?}");
        for name in ["cn.v4.lst", "cn.v6.lst", "out.rsc"] {
            assert_eq!(fs::read_to_string(dir.path().join(name)).unwrap(), "old");
        }
    }
}

#[test]
fn comments_and_ignored_invalid_entries_in_all_list_arguments() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("geoip.dat"), fixture()).unwrap();
    fs::write(dir.path().join("white.lst"), "  # heading\n\ninvalid # ignored\n1.1.1.1   # file DNS\n2001:db8::1 # v6 server\n192.0.2.1 # existing\n").unwrap();
    fs::write(
        dir.path().join("black.lst"),
        "  # heading\ninvalid\n192.0.2.130 # remove half\n",
    )
    .unwrap();
    let template = "<!-- geoip-extract-loop-begin -->\n<!-- $geoip-extract-item -->|<!-- $geoip-extract-item-comment -->\n<!-- geoip-extract-loop-end -->\n";
    fs::write(dir.path().join("test-v4.tpl"), template).unwrap();
    fs::write(dir.path().join("test-v6.tpl"), template).unwrap();
    let output = command(dir.path())
        .args([
            "--include-private",
            "no",
            "--whitelist",
            "bad,# ignore,1.1.1.1 # inline DNS,223.5.5.5/8 # normalized",
            "--whitelist-file",
            "white.lst",
            "--blacklist",
            "bad,# ignored,203.0.113.1 # absent",
            "--blacklist-file",
            "black.lst",
            "--template",
            "test-v4.tpl,test-v6.tpl",
            "--template-output",
            "v4.txt,v6.txt",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("v4.txt")).unwrap(),
        "1.1.1.1/32|inline DNS | file DNS\n223.0.0.0/8|normalized\n192.0.2.0/25|existing\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("v6.txt")).unwrap(),
        "::/0|v6 server\n"
    );
}

#[test]
fn template_warnings_include_filename_and_condition_comments_render() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("geoip.dat"), fixture()).unwrap();
    let template = "<!-- geoip-extract-loop-begin -->\n<!-- $geoip-extract-item --> <!-- if $geoip-extract-item-comment | 'comment=\"$geoip-extract-item-comment\"' -->\n<!-- geoip-extract-loop-end -->\n<!-- $geoip-extract-ite -->\n";
    fs::write(dir.path().join("test-v4.tpl"), template).unwrap();
    let result = command(dir.path())
        .args([
            "--include-private",
            "no",
            "--whitelist",
            "1.1.1.1 # DNS",
            "--template",
            "test-v4.tpl",
            "--template-output",
            "out.rsc",
        ])
        .output()
        .unwrap();
    assert!(result.status.success());
    let logs = String::from_utf8(result.stderr).unwrap();
    assert!(logs.starts_with("cn.v4.lst ->"));
    assert_eq!(logs.matches("Warning:").count(), 1);
    assert!(logs.contains("test-v4.tpl: unknown template variable: $geoip-extract-ite"));
    let output = fs::read_to_string(dir.path().join("out.rsc")).unwrap();
    assert_eq!(
        output,
        "1.1.1.1/32 comment=\"DNS\"\n192.0.2.0/25 \n192.0.2.128/25 \n<!-- $geoip-extract-ite -->\n"
    );
}

#[test]
fn template_tags_match_normalized_filename_stem() {
    let dir = tempfile::tempdir().unwrap();
    let mut list = GeoIpList::decode(fixture().as_slice()).unwrap();
    for code in ["HK", "MO", "US"] {
        list.entry.push(GeoIp {
            country_code: code.into(),
            inverse_match: false,
            cidr: vec![],
        });
    }
    fs::write(dir.path().join("geoip.dat"), list.encode_to_vec()).unwrap();
    let template = "tags=<!-- $geoip-extract-tags -->\n<!-- if $geoip-extract-tags | 'list=$geoip-extract-tags' -->\n<!-- geoip-extract-loop-begin -->\n<!-- $geoip-extract-item --> list=<!-- $geoip-extract-tags -->\n<!-- geoip-extract-loop-end -->\n";
    fs::write(dir.path().join("tags-v4.tpl"), template).unwrap();
    for (tags, expected) in [("CN,hk,MO,us,cn", "cn-hk-mo-us"), ("CN", "cn")] {
        let output = command(dir.path())
            .args([
                "-t",
                tags,
                "-4",
                "--include-private",
                "no",
                "--ipv4-output",
                "custom.lst",
                "--template",
                "tags-v4.tpl",
                "--template-output",
                "custom.rsc",
            ])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("Warning:"));
        let text = fs::read_to_string(dir.path().join("custom.rsc")).unwrap();
        assert_eq!(
            text,
            format!(
                "tags={expected}\nlist={expected}\n192.0.2.0/25 list={expected}\n192.0.2.128/25 list={expected}\n"
            )
        );
    }
}
