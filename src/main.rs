#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod ble;
mod eq_dsp;
mod icons;
mod prefs;
mod protocol;
mod tray;
mod ui;
mod usb;

use std::path::PathBuf;
use std::process::ExitCode;

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

fn print_help() {
    println!(
        "OpenTempo {APP_VERSION} — Lightweight open-source controller for Edifier USB & Bluetooth audio devices"
    );
    println!();
    println!("USAGE:");
    println!("  opentempo [OPTIONS]");
    println!();
    println!("OPTIONS:");
    println!("  --screenshot <FILE.png>   Render GUI in background, save screenshot to FILE.png, and exit");
    println!("  --list-devices            List connected Edifier USB HID devices (VID 0x2D99) and exit");
    println!("  --scan-bluetooth          Scan for Edifier Bluetooth LE devices and exit");
    println!("  --probe                   Connect read-only to the first USB device and print capabilities");
    println!("  --version                 Print version information");
    println!("  -h, --help                Show this help message");
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mut screenshot_path: Option<PathBuf> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_help();
                return ExitCode::SUCCESS;
            }
            "--version" | "-V" => {
                println!("opentempo {APP_VERSION}");
                return ExitCode::SUCCESS;
            }
            "--list-devices" => {
                match usb::enumerate_edifier_hid() {
                    Ok(devs) if devs.is_empty() => {
                        println!("No Edifier USB HID devices detected (VID 0x2D99).");
                    }
                    Ok(devs) => {
                        println!("Detected {} Edifier USB HID device(s):", devs.len());
                        for d in devs {
                            println!(
                                "  {}  VID=0x{:04X} PID=0x{:04X} UsagePage=0x{:04X} Path={}",
                                d.name, d.vid, d.pid, d.usage_page, d.id
                            );
                        }
                    }
                    Err(e) => {
                        eprintln!("Error scanning USB HID devices: {e}");
                        return ExitCode::FAILURE;
                    }
                }
                return ExitCode::SUCCESS;
            }
            "--probe-ble" => {
                if let Err(e) = ble::probe_first_ble_device() {
                    eprintln!("BLE probe error: {e}");
                    return ExitCode::FAILURE;
                }
                return ExitCode::SUCCESS;
            }
            "--ble-worker" => {
                ble::run_ble_worker_process();
                return ExitCode::SUCCESS;
            }
            "--scan-bluetooth" => {
                match ble::scan_edifier_ble_cli() {
                    Ok(devs) if devs.is_empty() => {
                        println!("No Edifier Bluetooth LE devices detected.");
                    }
                    Ok(devs) => {
                        println!("Detected {} Edifier Bluetooth LE device(s):", devs.len());
                        for d in devs {
                            println!("  {}  id={}", d.name, d.id);
                        }
                    }
                    Err(e) => {
                        eprintln!("Bluetooth scan error: {e}");
                        return ExitCode::FAILURE;
                    }
                }
                return ExitCode::SUCCESS;
            }
            "--probe" => {
                if let Err(e) = usb::probe_first_usb_device() {
                    eprintln!("Probe error: {e}");
                    return ExitCode::FAILURE;
                }
                return ExitCode::SUCCESS;
            }
            "--screenshot" => {
                if i + 1 >= args.len() {
                    eprintln!("Error: --screenshot requires an output file path.");
                    return ExitCode::from(2);
                }
                screenshot_path = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            other if other.starts_with("--screenshot=") => {
                let p = &other["--screenshot=".len()..];
                if p.is_empty() {
                    eprintln!("Error: --screenshot requires a non-empty file path.");
                    return ExitCode::from(2);
                }
                screenshot_path = Some(PathBuf::from(p));
            }
            unknown => {
                eprintln!("Unknown option: {unknown}");
                eprintln!("Run with --help for usage.");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let is_screenshot = screenshot_path.is_some();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("OpenTempo — Edifier Audio Controller")
        .with_inner_size([1240.0, 780.0])
        .with_min_inner_size([960.0, 620.0]);

    if is_screenshot {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }

    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    #[cfg(target_os = "macos")]
    if is_screenshot {
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            builder.with_activate_ignoring_other_apps(false);
        }));
    }

    match eframe::run_native(
        "OpenTempo",
        options,
        Box::new(move |cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            ui::configure_theme(&cc.egui_ctx);
            Ok(Box::new(ui::OpenTempoApp::new(screenshot_path)))
        }),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Failed to launch OpenTempo GUI: {err}");
            ExitCode::FAILURE
        }
    }
}
