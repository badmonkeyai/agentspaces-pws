// Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0.
/// Native setup never inherits a shell command assembled from a path. Bound native setup/inspection to 15 s.
pub fn command(program: &str, args: &[String]) -> Result<String, String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run {program} (install the native CLI first): {e}"))?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    // Drain pipes concurrently so verbose validation cannot deadlock the child. Bound captured diagnostics.
    let drain = |pipe: Box<dyn Read + Send>| {
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut pipe = pipe;
            let mut chunk = [0; 4096];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if buf.len() < 262_144 {
                            buf.extend_from_slice(&chunk[..n.min(262_144 - buf.len())]);
                        }
                    }
                }
            }
            let _ = send.send(String::from_utf8_lossy(&buf).into_owned());
        });
        receive
    };
    let out = drain(Box::new(stdout));
    let err = drain(Box::new(stderr));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{program} setup/inspection exceeded 15 seconds"));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let remaining = || deadline.saturating_duration_since(std::time::Instant::now());
    let output = out
        .recv_timeout(remaining())
        .map_err(|_| "native output pipe exceeded setup deadline")?;
    let error = err
        .recv_timeout(remaining())
        .map_err(|_| "native error pipe exceeded setup deadline")?;
    if status.success() {
        Ok(output)
    } else {
        Err(format!(
            "{program} {} failed: {}",
            args.join(" "),
            error.chars().take(2000).collect::<String>()
        ))
    }
}
