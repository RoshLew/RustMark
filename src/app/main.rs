#![windows_subsystem = "windows"]

mod app;
<<<<<<< Updated upstream
mod book;
=======
>>>>>>> Stashed changes
mod commands;
mod dialogs;
mod editor;
mod files;
<<<<<<< Updated upstream
mod print;
mod render;
=======
>>>>>>> Stashed changes
mod selftest;
mod system;
mod win;

use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

fn main() {
    // The folder picker and the spell checker are COM objects.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--selftest") {
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
        std::process::exit(selftest::run());
    }
    match app::create(&args, true) {
        Ok(a) => std::process::exit(app::message_loop(&a)),
        Err(e) => {
            let t = win::wide(&format!("Could not start {}: {e}", app::APP_NAME));
            unsafe {
                MessageBoxW(None, win::pw(&t), windows::core::w!("Error"), MB_OK | MB_ICONERROR);
            }
            std::process::exit(1);
        }
    }
}
