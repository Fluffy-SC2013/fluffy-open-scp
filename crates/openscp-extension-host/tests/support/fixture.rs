//! Opt-in native test helper; never a production runtime dependency.
use serde_json::json;
use std::{
    env, fs,
    io::{self, Write},
    process::{self, Command},
    thread,
    time::Duration,
};

fn result(path: &str) {
    if let Some(file) = env::var_os("OPENSCP_RESULT_FILE") {
        fs::write("artifact.bin", b"community-output").unwrap();
        fs::write(
            file,
            serde_json::to_vec(
                &json!({"summary":"built", "artifacts":[{"path":path,"kind":"package"}],
            "diagnostics":[{"severity":"warning","message":"source warning"}]}),
            )
            .unwrap(),
        )
        .unwrap();
    }
}
fn main() {
    let args: Vec<_> = env::args().collect();
    match args.get(1).map(String::as_str).unwrap_or("inspect") {
        "inspect" => {
            println!(
                "{}",
                json!({"args":&args[2..],"cwd":env::current_dir().unwrap(),"hasResultEnv":env::var_os("OPENSCP_RESULT_FILE").is_some(),"tmpdir":env::var_os("TMPDIR").map(|s| s.to_string_lossy().into_owned()),"tmp":env::var_os("TMP").map(|s| s.to_string_lossy().into_owned()),"temp":env::var_os("TEMP").map(|s| s.to_string_lossy().into_owned())})
            );
            eprintln!("source stderr");
            result("artifact.bin");
        }
        "fail" => {
            println!("raw failure stdout");
            eprintln!("raw failure stderr");
            result("artifact.bin");
            process::exit(7);
        }
        "flood" => {
            for _ in 0..256 {
                io::stdout().write_all(&[b'o'; 8192]).unwrap();
                io::stderr().write_all(&[b'e'; 8192]).unwrap();
            }
        }
        "missing" => {}
        "partial" => {
            result("artifact.bin");
            let file = env::var_os("OPENSCP_RESULT_FILE").unwrap();
            let mut value: serde_json::Value =
                serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            value["artifacts"]
                .as_array_mut()
                .unwrap()
                .push(json!({"path":"missing.bin"}));
            fs::write(file, serde_json::to_vec(&value).unwrap()).unwrap();
        }
        "escape" => result("../outside.bin"),
        "linked" => {
            let outside = env::current_dir()
                .unwrap()
                .parent()
                .unwrap()
                .join("outside");
            fs::create_dir(&outside).unwrap();
            fs::write(outside.join("payload"), b"outside").unwrap();
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let output = Command::new("cmd.exe")
                    .creation_flags(0x08000000)
                    .args(["/C", "mklink", "/J", "link"])
                    .arg(&outside)
                    .output()
                    .unwrap();
                assert!(output.status.success(), "{:?}", output);
            }
            #[cfg(unix)]
            std::os::unix::fs::symlink(&outside, "link").unwrap();
            result("link/payload");
        }
        "invalid" => fs::write(env::var_os("OPENSCP_RESULT_FILE").unwrap(), b"{broken").unwrap(),
        "duplicate" => fs::write(
            env::var_os("OPENSCP_RESULT_FILE").unwrap(),
            br#"{"summary":"a","summary":"b"}"#,
        )
        .unwrap(),
        "oversize" => fs::write(
            env::var_os("OPENSCP_RESULT_FILE").unwrap(),
            vec![b' '; 1024 * 1024 + 1],
        )
        .unwrap(),
        "sleep" => {
            fs::write("started", b"ready").unwrap();
            thread::sleep(Duration::from_secs(60));
        }
        "tree" | "parent-exit" => {
            let child = Command::new(env::current_exe().unwrap())
                .args(["child-write", "survived"])
                .spawn()
                .unwrap();
            fs::write("child-pid", child.id().to_string()).unwrap();
            // Retain inherited pipes to exercise descendant cleanup after parent exit.
            std::mem::forget(child);
            if args[1] == "tree" {
                thread::sleep(Duration::from_secs(60));
            }
        }
        "child-write" => {
            thread::sleep(Duration::from_millis(1500));
            fs::write(&args[2], b"alive").unwrap();
        }
        _ => process::exit(9),
    }
}
