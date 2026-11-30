#![windows_subsystem = "windows"]
mod audio;
mod checks;
mod desktop;
mod drawing;
mod model;
mod ui;
mod worker;

use crate::model::{Backend, Config, Res};
use std::{fs, io::Write, path::Path};

fn log(text: &str) {
    if let Ok(dir) = model::data_dir() {
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("app.log");
        if fs::metadata(&path).is_ok_and(|m| m.len() > 1024 * 1024) {
            let _ = fs::rename(&path, dir.join("app.log.old"));
        }
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "[Rust] {text}");
        }
    }
}
fn diagnose(dir: &Path) -> Res<serde_json::Value> {
    use windows::Win32::System::Com::*;
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    };
    let outcome = (|| -> Res<_> {
        let audio = audio::Audio::new(audio::Wake::new())?;
        let state = audio.read()?;
        Ok(
            serde_json::json!({"Version":env!("CARGO_PKG_VERSION"),"Backend":"Rust / Windows Core Audio","Notifications":audio.reliable,"Audio":state,"Config":Config::load(dir)?,"Panel":ui::panel_diagnostics(),"SpeakerTargets":desktop::speaker_targets()}),
        )
    })();
    unsafe {
        CoUninitialize();
    }
    outcome
}
fn run() -> Res<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if matches!(args.first().map(String::as_str), Some("--quit")) {
        return ui::request_quit();
    }
    let dir = model::data_dir()?;
    if let Some(flag) = args.first()
        && ["--diagnose", "--self-test"].contains(&flag.as_str())
    {
        let path = args.get(1).ok_or("缺少报告路径")?;
        let result = if flag == "--diagnose" {
            diagnose(&dir)
        } else {
            checks::run()
        };
        match result {
            Ok(value) => fs::write(path, serde_json::to_vec_pretty(&value)?)?,
            Err(e) => {
                fs::write(path, e.to_string())?;
                return Err(e);
            }
        }
        return Ok(());
    }
    let preview = args.iter().any(|x| x == "--preview" || x == "/preview");
    let background = args.iter().any(|x| x == "/background");
    let present = args.iter().any(|x| x == "--present");
    let config = Config::load(&dir)?;
    ui::launch(dir, config, background, present, preview)
}
fn main() {
    if let Err(e) = run() {
        log(&e.to_string());
        if !std::env::args().any(|x| x.starts_with("--") && x != "--present" && x != "--preview") {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                    std::ptr::null_mut(),
                    model::wide(&e.to_string()).as_ptr(),
                    model::wide("声景").as_ptr(),
                    0x10,
                );
            }
        }
        std::process::exit(1);
    }
}
