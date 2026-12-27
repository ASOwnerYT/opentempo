//! Native cross-platform desktop UI for OpenTempo built with `egui` / `eframe`.
//!
//! - Real USB HID & Bluetooth Low Energy (ConneX) device control (no demo/preview mode).
//! - Dynamic UI driven by `CM_D8` (`D8Capabilities`) so unsupported settings are hidden.
//! - Exact mode tables from `NoiseReduction.json`, `SoundModes.json`, and `EQ.json`.
//! - Developer Mode toggle (off by default) for HID/BLE Monitor & Protocol Info.
//! - Open-licensed Lucide SVG icons (ISC License) throughout.

use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText,
    Sense, Shape, Stroke, Ui, Vec2,
};

use crate::ble::BleWorkerHandle;
use crate::eq_dsp::{
    compute_frequency_curve, default_headset_bands, default_speaker_bands, EqBand, FilterType,
};
use crate::icons::{show_icon, Icon};
use crate::prefs::{apply_autostart, AppPreferences};
use crate::protocol::{
    anc_modes_for_index, cmd, eq_presets_for_index, format_hex, is_ambient_anc_mode,
    payload_ambient_light, payload_anc, payload_auto_shutdown, payload_custom_eq,
    payload_eq_preset, payload_input_source, payload_prompt_level, payload_prompt_tone_toggle,
    payload_sound_mode, payload_volume, sound_modes_for_index, CHANNEL_PRIMARY, D8Capabilities,
    DeviceKind, EDIFIER_VID, EncryptionMode, SUPPORTED_PRODUCTS,
};
use crate::tray::{slice_to_owned, NativeTray, TrayAction, TrayStateSnapshot};
use crate::usb::{
    DeviceTelemetry, DiscoveredDevice, PacketLogEntry, TransportEvent, TransportKind,
    UsbWorkerHandle,
};

// Theme tokens from app/config/ui_color_config.py
const BG_WINDOW: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);
const BG_CONTENT: Color32 = Color32::from_rgb(0x21, 0x21, 0x21);
const BG_CARD: Color32 = Color32::from_rgb(0x22, 0x25, 0x2C);
const BG_CARD_DARK: Color32 = Color32::from_rgb(0x1D, 0x1E, 0x20);
const BG_CONTROL: Color32 = Color32::from_rgb(0x3C, 0x3D, 0x40);
const BG_SELECTED: Color32 = Color32::from_rgb(0x44, 0x43, 0x3F);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x33, 0x36, 0x3E);
const BORDER_UNSELECTED: Color32 = Color32::from_rgb(0x45, 0x46, 0x48);
const ACCENT_GOLD: Color32 = Color32::from_rgb(0xF2, 0xB3, 0x75);
const ACCENT_LIME: Color32 = Color32::from_rgb(0xA1, 0xE6, 0x5D);
const ACCENT_CYAN: Color32 = Color32::from_rgb(0x63, 0xC5, 0xDA);
const ACCENT_RED: Color32 = Color32::from_rgb(0xE0, 0x6C, 0x75);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
const TEXT_MUTED: Color32 = Color32::from_rgb(0x9E, 0xA4, 0xB0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavTab {
    Overview,
    Equalizer,
    Lighting,
    Settings,
    Monitor,
}

const INPUT_SOURCES: &[(u8, &str)] = &[
    (0x01, "Bluetooth"),
    (0x02, "USB Audio"),
    (0x03, "AUX"),
    (0x04, "Optical"),
    (0x05, "Coaxial"),
    (0x06, "Line In"),
];

const LIGHT_MODES: &[(u8, &str)] = &[
    (0x01, "Rainbow Flow"),
    (0x02, "Tidal Glow"),
    (0x03, "Meteor"),
    (0x04, "Breathing"),
    (0x05, "Mood Rhythm"),
    (0x06, "Solid Color"),
    (0x07, "Music Rhythm"),
    (0x08, "Abyss Pulse"),
    (0x09, "Twin Stars"),
    (0x0A, "Energy Stack"),
    (0x0B, "Color Gradient"),
    (0x0C, "Lights Off"),
];

const LIGHT_SWATCHES: &[(u8, u8, u8)] = &[
    (0xF2, 0xB3, 0x75),
    (0xA1, 0xE6, 0x5D),
    (0x52, 0xC4, 0xFF),
    (0x8C, 0x6E, 0xFF),
    (0xFF, 0x5E, 0x8E),
    (0xFF, 0x7A, 0x3D),
    (0x2E, 0xE5, 0xB5),
    (0xFF, 0xFF, 0xFF),
];

const SHUTDOWN_TIMERS: &[(u16, &str)] = &[
    (0, "Off"),
    (10, "10 min"),
    (15, "15 min"),
    (20, "20 min"),
    (30, "30 min"),
    (60, "60 min"),
    (90, "90 min"),
    (180, "180 min"),
];

pub fn configure_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_WINDOW;
    visuals.panel_fill = BG_WINDOW;
    visuals.faint_bg_color = BG_CARD_DARK;
    visuals.extreme_bg_color = BG_WINDOW;
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.bg_fill = BG_CONTROL;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_UNSELECTED);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x4A, 0x4B, 0x50);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_GOLD);
    visuals.widgets.active.bg_fill = BG_SELECTED;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, ACCENT_GOLD);
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, ACCENT_GOLD);
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(0xF2, 0xB3, 0x75, 55);
    visuals.selection.stroke = Stroke::new(1.2_f32, ACCENT_GOLD);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(10.0, 10.0);
    style.spacing.button_padding = Vec2::new(12.0, 7.0);
    style.spacing.slider_width = 220.0;
    ctx.set_style(style);
}

pub struct OpenTempoApp {
    usb: UsbWorkerHandle,
    ble: BleWorkerHandle,
    evt_rx: Receiver<TransportEvent>,
    packet_log: VecDeque<PacketLogEntry>,
    tray: Option<NativeTray>,
    quitting: bool,

    usb_devices: Vec<DiscoveredDevice>,
    ble_devices: Vec<DiscoveredDevice>,
    ble_scanning: bool,
    ble_auto_connect_pending: bool,
    connected: Option<DiscoveredDevice>,
    encryption: EncryptionMode,
    caps: D8Capabilities,
    last_error: Option<String>,
    status_toast: String,

    active_tab: NavTab,
    prefs: AppPreferences,

    // Live device telemetry & controls state
    device_name_edit: String,
    firmware_version: String,
    mac_address: String,
    battery_pct: Option<u8>,
    volume: u8,
    max_volume: u8,
    muted: bool,
    pre_mute_volume: u8,
    bass_boost_db: i8,

    // Dynamic ANC & Sound Scene state (populated directly from CM_CC and CM_08!)
    anc_table_index: Option<u8>,
    anc_mode_rr: u8,
    ambient_gain_db: i8,
    ambient_gain_supported: bool,

    scene_table_index: Option<u8>,
    sound_mode_rr: u8,

    input_source: u8,
    head_tracking: bool,

    // Equalizer
    eq_preset_id: u8,
    eq_bands: Vec<EqBand>,

    // Ambient Lighting (only shown when caps.supports_lighting())
    light_enabled: bool,
    light_mode: u8,
    light_rgb: [u8; 3],
    light_brightness: u8,
    light_speed: u8,
    light_auto_off: u8,
    smart_lighting: bool,

    // Device Settings
    auto_shutdown_min: u16,
    idle_power_off: bool,
    prompt_level: u8,
    tone_power: bool,
    tone_bt: bool,
    tone_light: bool,
    tone_mode: bool,
    mic_muted: bool,
    mic_sidetone: bool,

    // Screenshot automation state
    screenshot_path: Option<PathBuf>,
    frame_count: u32,
    screenshot_requested: bool,
}

impl OpenTempoApp {
    pub fn new(screenshot_path: Option<PathBuf>) -> Self {
        let prefs = AppPreferences::load();
        let is_screenshot = screenshot_path.is_some();

        let (evt_tx, evt_rx) = mpsc::channel();
        let start_time = Instant::now();
        let usb = UsbWorkerHandle::spawn(
            evt_tx.clone(),
            start_time,
            prefs.connect_usb_on_startup,
        );
        let ble = BleWorkerHandle::spawn(evt_tx, start_time);

        let mut ble_scanning = false;
        let mut ble_auto_connect_pending = false;
        if prefs.connect_bluetooth_on_startup && !is_screenshot {
            ble_scanning = true;
            ble_auto_connect_pending = true;
            ble.scan();
        }

        let tray = if is_screenshot {
            None
        } else {
            NativeTray::new().ok()
        };

        let status_toast = if prefs.connect_usb_on_startup {
            "Scanning USB devices...".to_string()
        } else if prefs.connect_bluetooth_on_startup {
            "Scanning Bluetooth devices...".to_string()
        } else {
            "Ready".to_string()
        };

        Self {
            usb,
            ble,
            evt_rx,
            packet_log: VecDeque::with_capacity(128),
            tray,
            quitting: false,
            usb_devices: Vec::new(),
            ble_devices: Vec::new(),
            ble_scanning,
            ble_auto_connect_pending,
            connected: None,
            encryption: EncryptionMode::None,
            caps: D8Capabilities::default(),
            last_error: None,
            status_toast,
            active_tab: NavTab::Overview,
            prefs,
            device_name_edit: String::new(),
            firmware_version: String::new(),
            mac_address: String::new(),
            battery_pct: None,
            volume: 16,
            max_volume: 32,
            muted: false,
            pre_mute_volume: 16,
            bass_boost_db: 0,
            anc_table_index: None,
            anc_mode_rr: 0x01,
            ambient_gain_db: 0,
            ambient_gain_supported: false,
            scene_table_index: None,
            sound_mode_rr: 0x00,
            input_source: 0x02,
            head_tracking: false,
            eq_preset_id: 0x00,
            eq_bands: default_headset_bands(),
            light_enabled: false,
            light_mode: 0x01,
            light_rgb: [0xF2, 0xB3, 0x75],
            light_brightness: 80,
            light_speed: 6,
            light_auto_off: 0,
            smart_lighting: false,
            auto_shutdown_min: 0,
            idle_power_off: false,
            prompt_level: 10,
            tone_power: true,
            tone_bt: true,
            tone_light: false,
            tone_mode: true,
            mic_muted: false,
            mic_sidetone: false,
            screenshot_path,
            frame_count: 0,
            screenshot_requested: false,
        }
    }

    fn all_discovered(&self) -> Vec<DiscoveredDevice> {
        let mut all = Vec::with_capacity(self.usb_devices.len() + self.ble_devices.len());
        all.extend(self.usb_devices.iter().cloned());
        all.extend(self.ble_devices.iter().cloned());
        all
    }

    fn connect_device(&mut self, dev: &DiscoveredDevice) {
        self.last_error = None;
        self.caps = D8Capabilities::default();
        self.anc_table_index = None;
        self.scene_table_index = None;
        self.battery_pct = None;
        self.firmware_version.clear();
        self.mac_address.clear();

        match dev.transport {
            TransportKind::Usb => {
                self.ble.disconnect();
                self.usb.connect(dev.id.clone());
                self.status_toast = format!("Connecting to {} via USB...", dev.name);
            }
            TransportKind::Bluetooth => {
                self.usb.disconnect();
                self.ble.connect(dev.id.clone());
                self.status_toast = format!("Connecting to {} via Bluetooth...", dev.name);
            }
        }
    }

    fn send_cmd(&mut self, cmd_index: u8, payload: Vec<u8>, note: impl Into<String>) {
        let note_s = note.into();
        let Some(ref dev) = self.connected else {
            return;
        };
        match dev.transport {
            TransportKind::Usb => self.usb.send(CHANNEL_PRIMARY, cmd_index, payload, note_s.clone()),
            TransportKind::Bluetooth => {
                self.ble.send(CHANNEL_PRIMARY, cmd_index, payload, note_s.clone())
            }
        }
        self.status_toast = note_s;
    }

    fn send_lighting_state(&mut self) {
        let mode = if self.light_enabled {
            self.light_mode
        } else {
            0x0C
        };
        let [r, g, b] = self.light_rgb;
        let payload = payload_ambient_light(
            0x01,
            mode,
            r,
            g,
            b,
            self.light_brightness,
            self.light_speed,
            mode,
        );
        self.send_cmd(
            cmd::AMBIENT_LIGHT_SET,
            payload,
            format!("Updated lighting ({}%)", self.light_brightness),
        );
    }

    fn send_custom_eq(&mut self) {
        let wires: Vec<_> = self.eq_bands.iter().map(|b| b.to_wire()).collect();
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as u32)
            .unwrap_or(0);
        let payload = payload_custom_eq(0x01, &wires, ts, "OpenTempo");
        self.send_cmd(
            cmd::CUSTOM_EQ_SET,
            payload,
            format!("Applied {}-band custom EQ", self.eq_bands.len()),
        );
    }

    fn poll_transport(&mut self) {
        while let Ok(evt) = self.evt_rx.try_recv() {
            match evt {
                TransportEvent::ScanComplete {
                    transport,
                    devices,
                    error,
                } => {
                    if let Some(err) = error {
                        self.last_error = Some(err);
                    }
                    match transport {
                        TransportKind::Usb => {
                            self.usb_devices = devices;
                            if self.connected.is_none() && self.usb_devices.is_empty() {
                                self.status_toast =
                                    "No USB device found. Connect via USB or scan Bluetooth."
                                        .to_string();
                            }
                        }
                        TransportKind::Bluetooth => {
                            self.ble_scanning = false;
                            let count = devices.len();
                            let auto_target = if self.ble_auto_connect_pending
                                && self.connected.is_none()
                            {
                                devices.first().cloned()
                            } else {
                                None
                            };
                            self.ble_auto_connect_pending = false;
                            self.ble_devices = devices;
                            if let Some(target) = auto_target {
                                self.connect_device(&target);
                            } else {
                                self.status_toast = if count == 0 {
                                    "No Bluetooth devices found.".to_string()
                                } else {
                                    format!("Found {count} Bluetooth device(s).")
                                };
                            }
                        }
                    }
                }
                TransportEvent::Connected { device, encryption } => {
                    self.encryption = encryption;
                    self.device_name_edit = device.name.clone();
                    self.eq_bands = match device.kind {
                        DeviceKind::Headset | DeviceKind::Dongle => default_headset_bands(),
                        DeviceKind::Soundbar | DeviceKind::Speaker => default_speaker_bands(),
                    };
                    let via = match device.transport {
                        TransportKind::Usb => "USB",
                        TransportKind::Bluetooth => "Bluetooth",
                    };
                    self.status_toast = format!("Connected to {} via {via}", device.name);
                    self.connected = Some(device);
                    self.active_tab = NavTab::Overview;
                }
                TransportEvent::Disconnected { transport, reason } => {
                    if self
                        .connected
                        .as_ref()
                        .map(|d| d.transport == transport)
                        .unwrap_or(false)
                    {
                        self.connected = None;
                        self.caps = D8Capabilities::default();
                        self.anc_table_index = None;
                        self.scene_table_index = None;
                        self.battery_pct = None;
                    }
                    self.status_toast = reason;
                }
                TransportEvent::PacketLog(entry) => {
                    if self.packet_log.len() >= 150 {
                        self.packet_log.pop_front();
                    }
                    self.packet_log.push_back(entry);
                }
                TransportEvent::Telemetry(t) => match t {
                    DeviceTelemetry::Encryption(e) => self.encryption = e,
                    DeviceTelemetry::Capabilities(caps) => {
                        self.caps = caps;
                        // Ensure active tab is still supported
                        if self.active_tab == NavTab::Lighting && !self.caps.supports_lighting() {
                            self.active_tab = NavTab::Overview;
                        }
                        if self.active_tab == NavTab::Equalizer && !self.caps.supports_eq() {
                            self.active_tab = NavTab::Overview;
                        }
                    }
                    DeviceTelemetry::FirmwareVersion(v) => self.firmware_version = v,
                    DeviceTelemetry::MacAddress(m) => self.mac_address = m,
                    DeviceTelemetry::DeviceName(n) => self.device_name_edit = n,
                    DeviceTelemetry::Volume { max, current } => {
                        if max > 0 {
                            self.max_volume = max;
                        }
                        self.volume = current.min(self.max_volume);
                        self.muted = self.volume == 0;
                    }
                    DeviceTelemetry::Battery(b) => self.battery_pct = Some(b),
                    DeviceTelemetry::Anc {
                        anc_index,
                        rr,
                        ambient_db,
                    } => {
                        self.anc_table_index = Some(anc_index);
                        self.anc_mode_rr = rr;
                        if let Some(db) = ambient_db {
                            self.ambient_gain_supported = true;
                            self.ambient_gain_db = db.clamp(-6, 6);
                        }
                    }
                    DeviceTelemetry::EqPreset(p) => self.eq_preset_id = p,
                    DeviceTelemetry::SoundMode { rr, scene_index } => {
                        self.sound_mode_rr = rr;
                        self.scene_table_index = Some(scene_index);
                    }
                    DeviceTelemetry::AutoShutdown(mins) => self.auto_shutdown_min = mins,
                    DeviceTelemetry::PromptLevel(lvl) => self.prompt_level = lvl.min(15),
                    DeviceTelemetry::Bass(db) => self.bass_boost_db = db,
                    DeviceTelemetry::IdlePowerOff(on) => self.idle_power_off = on,
                    DeviceTelemetry::AmbientLight {
                        mode,
                        r,
                        g,
                        b,
                        brightness,
                        speed,
                    } => {
                        self.light_mode = mode;
                        self.light_enabled = mode != 0x0C;
                        self.light_rgb = [r, g, b];
                        self.light_brightness = brightness;
                        self.light_speed = speed;
                    }
                },
            }
        }

        // Guard against staying on Monitor tab if developer mode was turned off
        if !self.prefs.developer_mode && self.active_tab == NavTab::Monitor {
            self.active_tab = NavTab::Overview;
        }
    }

    fn poll_and_sync_tray(&mut self, ctx: &egui::Context) {
        let actions = match self.tray {
            Some(ref mut tray) => tray.poll_actions(),
            None => return,
        };
        for action in actions {
            match action {
                TrayAction::ShowWindow => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayAction::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                TrayAction::SetAnc(rr) => {
                    if let Some(anc_idx) = self.anc_table_index {
                        self.anc_mode_rr = rr;
                        let db = if self.ambient_gain_supported
                            && is_ambient_anc_mode(anc_idx, rr)
                        {
                            Some(self.ambient_gain_db)
                        } else {
                            None
                        };
                        let label = anc_modes_for_index(anc_idx)
                            .iter()
                            .find(|&&(c, _)| c == rr)
                            .map(|&(_, l)| l)
                            .unwrap_or("Updated");
                        self.send_cmd(
                            cmd::ANC_SET,
                            payload_anc(anc_idx, rr, db),
                            format!("Noise Control -> {label}"),
                        );
                    }
                }
                TrayAction::SetSoundMode(rr) => {
                    if let Some(scene_idx) = self.scene_table_index {
                        self.sound_mode_rr = rr;
                        let label = sound_modes_for_index(scene_idx)
                            .iter()
                            .find(|&&(c, _)| c == rr)
                            .map(|&(_, l)| l)
                            .unwrap_or("Updated");
                        self.send_cmd(
                            cmd::SOUND_MODE_SET,
                            payload_sound_mode(rr, scene_idx),
                            format!("Sound Mode -> {label}"),
                        );
                    }
                }
                TrayAction::SetEq(eq_id) => {
                    self.eq_preset_id = eq_id;
                    let label = eq_presets_for_index(self.caps.eq_table_index)
                        .iter()
                        .find(|&&(c, _)| c == eq_id)
                        .map(|&(_, l)| l)
                        .unwrap_or("Updated");
                    self.send_cmd(
                        cmd::EQ_PRESET_SET,
                        payload_eq_preset(eq_id),
                        format!("EQ -> {label}"),
                    );
                }
            }
        }

        // Sync native tray menu items with live device state
        let status_line = if let Some(ref dev) = self.connected {
            let name = if self.device_name_edit.is_empty() {
                &dev.name
            } else {
                &self.device_name_edit
            };
            if self.caps.show_battery {
                if let Some(pct) = self.battery_pct {
                    format!("{name} · {pct}%")
                } else {
                    name.to_string()
                }
            } else {
                name.to_string()
            }
        } else {
            "OpenTempo — Disconnected".to_string()
        };

        let anc_modes = if self.connected.is_some() && self.caps.has_anc {
            self.anc_table_index
                .map(|i| slice_to_owned(anc_modes_for_index(i)))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let sound_modes = if self.connected.is_some() && self.caps.sound_scene_mode {
            self.scene_table_index
                .map(|i| slice_to_owned(sound_modes_for_index(i)))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let eq_modes = if self.connected.is_some() && self.caps.supports_eq() {
            slice_to_owned(eq_presets_for_index(self.caps.eq_table_index))
        } else {
            Vec::new()
        };

        let snap = TrayStateSnapshot {
            status_line,
            anc_modes,
            anc_current: self.anc_mode_rr,
            sound_modes,
            sound_current: self.sound_mode_rr,
            eq_modes,
            eq_current: self.eq_preset_id,
        };
        if let Some(ref mut tray) = self.tray {
            tray.sync_state(&snap);
        }
    }

    fn handle_screenshot_lifecycle(&mut self, ctx: &egui::Context) {
        let Some(ref target_path) = self.screenshot_path.clone() else {
            return;
        };
        ctx.request_repaint();

        let captured = ctx.input(|i| {
            i.events.iter().find_map(|ev| {
                if let egui::Event::Screenshot { image, .. } = ev {
                    Some(image.clone())
                } else {
                    None
                }
            })
        });

        if let Some(color_img) = captured {
            if let Err(err) = save_color_image_png(target_path, &color_img) {
                eprintln!(
                    "Failed to save screenshot to {}: {err}",
                    target_path.display()
                );
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        self.frame_count = self.frame_count.saturating_add(1);
        if self.frame_count >= 120 && !self.screenshot_requested {
            self.screenshot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
    }
}

fn save_color_image_png(path: &PathBuf, image: &egui::ColorImage) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let file = File::create(path).map_err(|e| e.to_string())?;
    let w = BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, image.size[0] as u32, image.size[1] as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    let mut raw = Vec::with_capacity(image.pixels.len() * 4);
    for c in &image.pixels {
        raw.extend_from_slice(&c.to_array());
    }
    writer.write_image_data(&raw).map_err(|e| e.to_string())?;
    Ok(())
}

impl eframe::App for OpenTempoApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_transport();
        self.poll_and_sync_tray(ctx);
        self.handle_screenshot_lifecycle(ctx);

        // Minimize to tray when Close is pressed and Minimize to Tray is enabled
        if self.prefs.minimize_to_tray
            && !self.quitting
            && self.tray.is_some()
            && self.screenshot_path.is_none()
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }

        // Poll gently for background USB/BLE/Tray updates
        ctx.request_repaint_after(std::time::Duration::from_millis(80));

        self.render_top_bar(ctx);
        self.render_sidebar(ctx);
        self.render_main_content(ctx);
    }
}

impl OpenTempoApp {
    fn render_top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_bar")
            .exact_height(64.0)
            .frame(
                Frame::new()
                    .fill(BG_WINDOW)
                    .inner_margin(Margin::symmetric(24, 10))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x23, 0x24, 0x28))),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    // Brand icon (Lucide audio-lines)
                    Frame::new()
                        .fill(BG_CARD)
                        .corner_radius(CornerRadius::same(8))
                        .stroke(Stroke::new(1.2_f32, ACCENT_GOLD))
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            show_icon(ui, Icon::AudioLines, 20.0, ACCENT_GOLD);
                        });

                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new("OpenTempo")
                                .size(17.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new("Edifier Audio Controller")
                                .size(11.0)
                                .color(TEXT_MUTED),
                        );
                    });

                    ui.add_space(22.0);

                    // Real USB & Bluetooth device selector
                    let all_devs = self.all_discovered();
                    let current_label = if let Some(ref dev) = self.connected {
                        let tag = match dev.transport {
                            TransportKind::Usb => "USB",
                            TransportKind::Bluetooth => "BT",
                        };
                        format!("{} ({tag})", dev.name)
                    } else if all_devs.is_empty() {
                        "No device connected".to_string()
                    } else {
                        "Select a device...".to_string()
                    };

                    let mut to_connect: Option<DiscoveredDevice> = None;
                    egui::ComboBox::from_id_salt("device_selector")
                        .width(230.0)
                        .selected_text(RichText::new(current_label).color(TEXT_PRIMARY))
                        .show_ui(ui, |ui| {
                            if all_devs.is_empty() {
                                ui.label(
                                    RichText::new("No Edifier devices found")
                                        .size(12.0)
                                        .color(TEXT_MUTED),
                                );
                            } else {
                                for d in &all_devs {
                                    let selected = self
                                        .connected
                                        .as_ref()
                                        .map(|c| c.id == d.id)
                                        .unwrap_or(false);
                                    let via = match d.transport {
                                        TransportKind::Usb => "USB",
                                        TransportKind::Bluetooth => "Bluetooth",
                                    };
                                    if ui
                                        .selectable_label(selected, format!("{}  ({via})", d.name))
                                        .clicked()
                                    {
                                        to_connect = Some(d.clone());
                                    }
                                }
                            }
                        });
                    if let Some(d) = to_connect {
                        self.connect_device(&d);
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // Scan Bluetooth button
                        let bt_label = if self.ble_scanning {
                            "Scanning BT..."
                        } else {
                            "Scan Bluetooth"
                        };
                        if icon_action_button(ui, Icon::Bluetooth, bt_label, ACCENT_CYAN).clicked()
                            && !self.ble_scanning
                        {
                            self.ble_scanning = true;
                            self.last_error = None;
                            self.status_toast = "Scanning Bluetooth Low Energy devices...".into();
                            self.ble.scan();
                        }

                        ui.add_space(6.0);

                        // Rescan USB button
                        if icon_action_button(ui, Icon::Usb, "Rescan USB", TEXT_PRIMARY).clicked() {
                            self.last_error = None;
                            self.status_toast = "Scanning USB HID devices...".into();
                            self.usb.rescan();
                        }

                        ui.add_space(8.0);

                        // Battery pill (only when device reports battery)
                        if self.connected.is_some() && self.caps.show_battery {
                            if let Some(pct) = self.battery_pct {
                                let batt_col = if pct > 25 { ACCENT_LIME } else { ACCENT_RED };
                                status_pill(ui, &format!("{pct}%"), batt_col, BG_CARD_DARK);
                                ui.add_space(6.0);
                            }
                        }

                        // Connection status pill
                        if let Some(ref dev) = self.connected {
                            let (col, txt) = match dev.transport {
                                TransportKind::Usb => (ACCENT_LIME, "USB Connected"),
                                TransportKind::Bluetooth => (ACCENT_CYAN, "Bluetooth"),
                            };
                            status_pill(ui, txt, col, BG_CARD_DARK);
                        } else {
                            status_pill(ui, "Disconnected", TEXT_MUTED, BG_CARD_DARK);
                        }
                    });
                });
            });
    }

    fn render_sidebar(&mut self, ctx: &egui::Context) {
        let connected = self.connected.is_some();
        let show_eq = connected && self.caps.supports_eq();
        let show_lighting = connected && self.caps.supports_lighting();

        egui::SidePanel::left("side_nav")
            .exact_width(172.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(BG_WINDOW)
                    .inner_margin(Margin::symmetric(12, 16)),
            )
            .show(ctx, |ui| {
                let mut items: Vec<(NavTab, Icon, &str, &str)> = vec![(
                    NavTab::Overview,
                    Icon::Headphones,
                    "Overview",
                    "Device & controls",
                )];
                if show_eq {
                    items.push((
                        NavTab::Equalizer,
                        Icon::SlidersHorizontal,
                        "Equalizer",
                        "Sound tuning",
                    ));
                }
                if show_lighting {
                    items.push((
                        NavTab::Lighting,
                        Icon::Sparkles,
                        "Lighting",
                        "Ambient RGB",
                    ));
                }
                items.push((NavTab::Settings, Icon::Settings, "Settings", "Device & app"));
                if self.prefs.developer_mode {
                    items.push((
                        NavTab::Monitor,
                        Icon::Terminal,
                        "HID Monitor",
                        "USB / BLE frames",
                    ));
                }

                for (tab, icon, title, sub) in items {
                    let selected = self.active_tab == tab;
                    let fill = if selected { BG_SELECTED } else { BG_CARD_DARK };
                    let stroke = if selected {
                        Stroke::new(1.2_f32, ACCENT_GOLD)
                    } else {
                        Stroke::new(1.0_f32, Color32::TRANSPARENT)
                    };
                    let title_color = if selected { ACCENT_GOLD } else { TEXT_PRIMARY };

                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.0), Sense::click());
                    let bg = if resp.hovered() && !selected {
                        BG_CARD
                    } else {
                        fill
                    };
                    ui.painter().rect(
                        rect,
                        CornerRadius::same(8),
                        bg,
                        stroke,
                        egui::StrokeKind::Inside,
                    );

                    if selected {
                        let bar = Rect::from_min_size(
                            Pos2::new(rect.left() + 4.0, rect.top() + 12.0),
                            Vec2::new(3.0, rect.height() - 24.0),
                        );
                        ui.painter()
                            .rect_filled(bar, CornerRadius::same(2), ACCENT_GOLD);
                    }

                    // Render crisp Lucide icon on the left
                    let icon_rect = Rect::from_center_size(
                        Pos2::new(rect.left() + 24.0, rect.center().y),
                        Vec2::splat(18.0),
                    );
                    icon.image(18.0, title_color).paint_at(ui, icon_rect);

                    ui.painter().text(
                        Pos2::new(rect.left() + 42.0, rect.top() + 18.0),
                        Align2::LEFT_CENTER,
                        title,
                        FontId::proportional(13.5),
                        title_color,
                    );
                    ui.painter().text(
                        Pos2::new(rect.left() + 42.0, rect.top() + 35.0),
                        Align2::LEFT_CENTER,
                        sub,
                        FontId::proportional(10.5),
                        TEXT_MUTED,
                    );

                    if resp.clicked() {
                        self.active_tab = tab;
                    }
                    ui.add_space(4.0);
                }

                // Only show Protocol Info card when Developer Mode is enabled
                if self.prefs.developer_mode {
                    let remaining = ui.available_height();
                    if remaining > 106.0 {
                        ui.add_space(remaining - 106.0);
                    }
                    Frame::new()
                        .fill(BG_CARD_DARK)
                        .corner_radius(CornerRadius::same(8))
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.horizontal(|ui| {
                                show_icon(ui, Icon::Code, 13.0, ACCENT_GOLD);
                                ui.label(
                                    RichText::new("Protocol Info")
                                        .size(11.0)
                                        .strong()
                                        .color(ACCENT_GOLD),
                                );
                            });
                            if let Some(ref dev) = self.connected {
                                ui.label(
                                    RichText::new(format!("VID 0x{:04X}", dev.vid))
                                        .size(10.5)
                                        .monospace()
                                        .color(TEXT_MUTED),
                                );
                                if dev.pid != 0 {
                                    ui.label(
                                        RichText::new(format!("PID 0x{:04X}", dev.pid))
                                            .size(10.5)
                                            .monospace()
                                            .color(TEXT_MUTED),
                                    );
                                }
                                ui.label(
                                    RichText::new(self.encryption.label())
                                        .size(10.0)
                                        .color(TEXT_MUTED),
                                );
                            } else {
                                ui.label(
                                    RichText::new("No active link")
                                        .size(10.5)
                                        .color(TEXT_MUTED),
                                );
                            }
                        });
                }
            });
    }

    fn render_main_content(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BG_CONTENT)
                    .inner_margin(Margin::same(20)),
            )
            .show(ctx, |ui| {
                if let Some(err_msg) = self.last_error.clone() {
                    let mut dismiss = false;
                    Frame::new()
                        .fill(Color32::from_rgb(0x33, 0x22, 0x24))
                        .corner_radius(CornerRadius::same(8))
                        .stroke(Stroke::new(1.0_f32, ACCENT_RED))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let text_w = (ui.available_width() - 84.0).max(160.0);
                            ui.horizontal_top(|ui| {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(text_w, 0.0),
                                    Layout::top_down(Align::LEFT),
                                    |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&err_msg)
                                                    .size(12.0)
                                                    .color(Color32::from_rgb(0xFF, 0xC6, 0xCA)),
                                            )
                                            .wrap(),
                                        );
                                    },
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Dismiss")
                                                    .size(11.5)
                                                    .color(TEXT_PRIMARY),
                                            )
                                            .fill(BG_CONTROL)
                                            .corner_radius(CornerRadius::same(4)),
                                        )
                                        .clicked()
                                    {
                                        dismiss = true;
                                    }
                                });
                            });
                        });
                    if dismiss {
                        self.last_error = None;
                    }
                    ui.add_space(10.0);
                }

                egui::ScrollArea::vertical().show(ui, |ui| match self.active_tab {
                    NavTab::Overview => {
                        if self.connected.is_some() {
                            self.render_overview_tab(ui);
                        } else {
                            self.render_disconnected_state(ui);
                        }
                    }
                    NavTab::Equalizer => self.render_equalizer_tab(ui),
                    NavTab::Lighting => self.render_lighting_tab(ui),
                    NavTab::Settings => self.render_settings_tab(ui),
                    NavTab::Monitor => self.render_monitor_tab(ui),
                });

                ui.add_space(8.0);
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&self.status_toast)
                                .size(11.5)
                                .color(TEXT_MUTED),
                        )
                        .truncate(),
                    );
                });
            });
    }

    fn render_disconnected_state(&mut self, ui: &mut Ui) {
        ui.add_space(48.0);
        ui.vertical_centered(|ui| {
            Frame::new()
                .fill(BG_CARD)
                .corner_radius(CornerRadius::same(14))
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .inner_margin(Margin::same(32))
                .show(ui, |ui| {
                    ui.set_max_width(520.0);
                    ui.vertical_centered(|ui| {
                        Frame::new()
                            .fill(BG_CARD_DARK)
                            .corner_radius(CornerRadius::same(32))
                            .inner_margin(Margin::same(18))
                            .show(ui, |ui| {
                                show_icon(ui, Icon::Headphones, 44.0, ACCENT_GOLD);
                            });
                        ui.add_space(16.0);
                        ui.label(
                            RichText::new("No Edifier Device Connected")
                                .size(21.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Connect your Edifier headphones or speakers over USB, or pair them over Bluetooth and scan below.",
                            )
                            .size(13.0)
                            .color(TEXT_MUTED),
                        );
                        ui.add_space(20.0);

                        ui.horizontal(|ui| {
                            ui.add_space(72.0);
                            if icon_action_button(ui, Icon::Usb, "Scan USB", ACCENT_GOLD).clicked()
                            {
                                self.last_error = None;
                                self.status_toast = "Scanning USB HID devices...".into();
                                self.usb.rescan();
                            }
                            ui.add_space(10.0);
                            let bt_txt = if self.ble_scanning {
                                "Scanning Bluetooth..."
                            } else {
                                "Scan Bluetooth"
                            };
                            if icon_action_button(ui, Icon::Bluetooth, bt_txt, ACCENT_CYAN)
                                .clicked()
                                && !self.ble_scanning
                            {
                                self.ble_scanning = true;
                                self.last_error = None;
                                self.status_toast = "Scanning Bluetooth Low Energy...".into();
                                self.ble.scan();
                            }
                        });

                        let devs = self.all_discovered();
                        if !devs.is_empty() {
                            ui.add_space(20.0);
                            ui.separator();
                            ui.add_space(12.0);
                            ui.label(
                                RichText::new("Detected Devices")
                                    .size(13.0)
                                    .strong()
                                    .color(ACCENT_GOLD),
                            );
                            ui.add_space(8.0);
                            let mut chosen: Option<DiscoveredDevice> = None;
                            for d in devs {
                                let icon = match d.transport {
                                    TransportKind::Usb => Icon::Usb,
                                    TransportKind::Bluetooth => Icon::Bluetooth,
                                };
                                let via = match d.transport {
                                    TransportKind::Usb => "USB",
                                    TransportKind::Bluetooth => "Bluetooth",
                                };
                                if icon_action_button(
                                    ui,
                                    icon,
                                    &format!("Connect to {} ({via})", d.name),
                                    TEXT_PRIMARY,
                                )
                                .clicked()
                                {
                                    chosen = Some(d);
                                }
                            }
                            if let Some(d) = chosen {
                                self.connect_device(&d);
                            }
                        }
                    });
                });
        });
    }

    fn render_overview_tab(&mut self, ui: &mut Ui) {
        let Some(dev) = self.connected.clone() else {
            return;
        };

        let total_w = ui.available_width();
        let left_w = (total_w * 0.42).clamp(310.0, 440.0);
        let right_w = (total_w - left_w - 16.0).max(300.0);

        ui.horizontal_top(|ui| {
            // LEFT COLUMN: Device Card + Volume/Bass (if supported)
            ui.vertical(|ui| {
                ui.set_width(left_w);

                // Device Hero Card
                card_frame(ui, BG_CARD, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            let title = if self.device_name_edit.is_empty() {
                                &dev.name
                            } else {
                                &self.device_name_edit
                            };
                            ui.label(
                                RichText::new(title)
                                    .size(21.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            let kind_str = match dev.kind {
                                DeviceKind::Headset => "Headphones",
                                DeviceKind::Soundbar => "Soundbar",
                                DeviceKind::Speaker => "Desktop Speaker",
                                DeviceKind::Dongle => "Wireless Dongle",
                            };
                            let via_str = match dev.transport {
                                TransportKind::Usb => "USB Connection",
                                TransportKind::Bluetooth => "Bluetooth Connection",
                            };
                            ui.label(
                                RichText::new(format!("{kind_str} · {via_str}"))
                                    .size(12.5)
                                    .color(TEXT_MUTED),
                            );
                        });
                        if !self.firmware_version.is_empty() {
                            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                                ui.label(
                                    RichText::new(format!("v{}", self.firmware_version))
                                        .size(12.0)
                                        .monospace()
                                        .color(ACCENT_GOLD),
                                );
                            });
                        }
                    });

                    ui.add_space(12.0);

                    // Clean flat showcase using consistent Lucide vector icon (no generated art)
                    Frame::new()
                        .fill(BG_CARD_DARK)
                        .corner_radius(CornerRadius::same(10))
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .inner_margin(Margin::symmetric(16, 44))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical_centered(|ui| {
                                let dev_icon = match dev.kind {
                                    DeviceKind::Headset => Icon::Headphones,
                                    DeviceKind::Soundbar | DeviceKind::Speaker => Icon::Speaker,
                                    DeviceKind::Dongle => Icon::RadioReceiver,
                                };
                                let tint = if self.caps.supports_lighting() && self.light_enabled {
                                    Color32::from_rgb(
                                        self.light_rgb[0],
                                        self.light_rgb[1],
                                        self.light_rgb[2],
                                    )
                                } else {
                                    ACCENT_GOLD
                                };
                                show_icon(ui, dev_icon, 92.0, tint);
                            });
                        });

                    // Battery / Developer metadata footer
                    let show_batt = self.caps.show_battery && self.battery_pct.is_some();
                    let show_dev_meta = self.prefs.developer_mode;
                    if show_batt || show_dev_meta {
                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if show_batt {
                                let pct = self.battery_pct.unwrap_or(0);
                                let bcol = if pct > 25 { ACCENT_LIME } else { ACCENT_RED };
                                show_icon(ui, Icon::Battery, 15.0, bcol);
                                ui.label(RichText::new("Battery").size(12.0).color(TEXT_MUTED));
                                ui.label(
                                    RichText::new(format!("{pct}%"))
                                        .size(13.0)
                                        .strong()
                                        .color(bcol),
                                );
                            }
                            if show_dev_meta {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if !self.mac_address.is_empty() {
                                        meta_chip(ui, "MAC", &self.mac_address);
                                    }
                                });
                            }
                        });
                    }
                });

                // Master Volume / Bass Enhancement Card (ONLY if supported by device)
                if self.caps.volume_settings || self.caps.bass_adjust {
                    ui.add_space(14.0);
                    card_frame(ui, BG_CARD, |ui| {
                        if self.caps.volume_settings {
                            ui.horizontal(|ui| {
                                show_icon(
                                    ui,
                                    if self.muted {
                                        Icon::VolumeX
                                    } else {
                                        Icon::Volume2
                                    },
                                    16.0,
                                    ACCENT_GOLD,
                                );
                                ui.label(
                                    RichText::new("Master Volume")
                                        .size(15.0)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let pct = if self.max_volume > 0 {
                                        ((self.volume as f32 / self.max_volume as f32) * 100.0)
                                            .round() as u32
                                    } else {
                                        0
                                    };
                                    ui.label(
                                        RichText::new(format!("{pct}%"))
                                            .size(13.5)
                                            .strong()
                                            .color(ACCENT_GOLD),
                                    );
                                });
                            });
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                let mute_lbl = if self.muted { "Unmute" } else { "Mute" };
                                if pill_button(ui, mute_lbl, self.muted, 66.0).clicked() {
                                    self.muted = !self.muted;
                                    if self.muted {
                                        self.pre_mute_volume = self.volume;
                                        self.volume = 0;
                                    } else {
                                        self.volume = self.pre_mute_volume.max(4);
                                    }
                                    let v = self.volume;
                                    self.send_cmd(
                                        cmd::VOLUME_SET,
                                        payload_volume(v),
                                        format!("Volume set to {v}/{}", self.max_volume),
                                    );
                                }
                                ui.spacing_mut().slider_width =
                                    (ui.available_width() - 12.0).max(120.0);
                                let mut vol = self.volume;
                                if ui
                                    .add(
                                        egui::Slider::new(&mut vol, 0..=self.max_volume)
                                            .show_value(false),
                                    )
                                    .changed()
                                {
                                    self.volume = vol;
                                    self.muted = vol == 0;
                                    self.send_cmd(
                                        cmd::VOLUME_SET,
                                        payload_volume(vol),
                                        format!("Volume set to {vol}/{}", self.max_volume),
                                    );
                                }
                            });
                        }

                        if self.caps.bass_adjust {
                            if self.caps.volume_settings {
                                ui.add_space(12.0);
                            }
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Bass Enhancement")
                                        .size(13.5)
                                        .color(TEXT_PRIMARY),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("{:+} dB", self.bass_boost_db))
                                            .size(12.5)
                                            .monospace()
                                            .color(ACCENT_GOLD),
                                    );
                                });
                            });
                            ui.spacing_mut().slider_width = ui.available_width() - 8.0;
                            let mut bass = self.bass_boost_db;
                            if ui
                                .add(egui::Slider::new(&mut bass, -6..=6).show_value(false))
                                .changed()
                            {
                                self.bass_boost_db = bass;
                                self.send_cmd(
                                    cmd::BASS_SET,
                                    vec![bass as u8],
                                    format!("Bass set to {:+} dB", bass),
                                );
                            }
                        }
                    });
                }
            });

            ui.add_space(16.0);

            // RIGHT COLUMN: Only cards supported by this device's CM_D8 capabilities!
            ui.vertical(|ui| {
                ui.set_width(right_w);

                if !self.caps.loaded {
                    card_frame(ui, BG_CARD, |ui| {
                        ui.horizontal(|ui| {
                            show_icon(ui, Icon::RefreshCw, 16.0, ACCENT_GOLD);
                            ui.label(
                                RichText::new("Reading device capabilities...")
                                    .size(14.0)
                                    .color(TEXT_PRIMARY),
                            );
                        });
                    });
                    return;
                }

                // 1. Noise Control (ANC) — exact table from NoiseReduction.json[anc_table_index]
                if self.caps.has_anc {
                    if let Some(anc_idx) = self.anc_table_index {
                        let modes = anc_modes_for_index(anc_idx);
                        card_frame(ui, BG_CARD, |ui| {
                            ui.horizontal(|ui| {
                                show_icon(ui, Icon::Shield, 16.0, ACCENT_GOLD);
                                ui.label(
                                    RichText::new("Noise Control")
                                        .size(15.0)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let cur = modes
                                        .iter()
                                        .find(|&&(rr, _)| rr == self.anc_mode_rr)
                                        .map(|&(_, l)| l)
                                        .unwrap_or("Active");
                                    ui.label(RichText::new(cur).size(12.5).color(ACCENT_GOLD));
                                });
                            });
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                let cols = modes.len().min(6).max(2) as f32;
                                let btn_w =
                                    ((ui.available_width() - (cols - 1.0) * 6.0 - 2.0) / cols)
                                        .max(76.0);
                                for &(rr, label) in modes {
                                    let sel = self.anc_mode_rr == rr;
                                    if pill_button_compact(ui, label, sel, btn_w).clicked() {
                                        self.anc_mode_rr = rr;
                                        let db = if self.ambient_gain_supported
                                            && is_ambient_anc_mode(anc_idx, rr)
                                        {
                                            Some(self.ambient_gain_db)
                                        } else {
                                            None
                                        };
                                        self.send_cmd(
                                            cmd::ANC_SET,
                                            payload_anc(anc_idx, rr, db),
                                            format!("Noise Control -> {label}"),
                                        );
                                    }
                                }
                            });

                            if self.ambient_gain_supported
                                && is_ambient_anc_mode(anc_idx, self.anc_mode_rr)
                            {
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    show_icon(ui, Icon::Ear, 14.0, TEXT_MUTED);
                                    ui.label(
                                        RichText::new("Ambient Sound Gain")
                                            .size(12.5)
                                            .color(TEXT_MUTED),
                                    );
                                    ui.spacing_mut().slider_width =
                                        (ui.available_width() - 62.0).max(120.0);
                                    let mut gain = self.ambient_gain_db;
                                    if ui
                                        .add(
                                            egui::Slider::new(&mut gain, -6..=6).show_value(false),
                                        )
                                        .changed()
                                    {
                                        self.ambient_gain_db = gain;
                                        self.send_cmd(
                                            cmd::ANC_SET,
                                            payload_anc(anc_idx, self.anc_mode_rr, Some(gain)),
                                            format!("Ambient gain -> {:+} dB", gain),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(format!("{:+} dB", self.ambient_gain_db))
                                            .size(12.0)
                                            .monospace()
                                            .color(ACCENT_GOLD),
                                    );
                                });
                            }
                        });
                        ui.add_space(14.0);
                    }
                }

                // 2. Audio Input Source (only if supported)
                if self.caps.input_source {
                    card_frame(ui, BG_CARD, |ui| {
                        ui.label(
                            RichText::new("Audio Input Source")
                                .size(15.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            let btn_w = ((ui.available_width() - 24.0) / 3.0).max(100.0);
                            for &(id, name) in INPUT_SOURCES {
                                let sel = self.input_source == id;
                                if pill_button(ui, name, sel, btn_w).clicked() {
                                    self.input_source = id;
                                    self.send_cmd(
                                        cmd::INPUT_SOURCE_SET,
                                        payload_input_source(id),
                                        format!("Input Source -> {name}"),
                                    );
                                }
                            }
                        });
                    });
                    ui.add_space(14.0);
                }

                // 3. Sound Scene Mode — exact table from SoundModes.json[scene_table_index]
                if self.caps.sound_scene_mode {
                    if let Some(scene_idx) = self.scene_table_index {
                        let modes = sound_modes_for_index(scene_idx);
                        card_frame(ui, BG_CARD, |ui| {
                            ui.horizontal(|ui| {
                                show_icon(ui, Icon::Music, 16.0, ACCENT_GOLD);
                                ui.label(
                                    RichText::new("Sound Scene Mode")
                                        .size(15.0)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                            });
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                let cols = modes.len().min(4).max(2) as f32;
                                let tile_w =
                                    ((ui.available_width() - (cols - 1.0) * 10.0) / cols).max(110.0);
                                for &(rr, title) in modes {
                                    let sel = self.sound_mode_rr == rr;
                                    let icon = if title.contains("Game") {
                                        Icon::Gamepad
                                    } else if title.contains("Spatial") || title.contains("Dolby") {
                                        Icon::Orbit
                                    } else {
                                        Icon::Music
                                    };
                                    if mode_tile(ui, icon, title, sel, tile_w).clicked() {
                                        self.sound_mode_rr = rr;
                                        self.send_cmd(
                                            cmd::SOUND_MODE_SET,
                                            payload_sound_mode(rr, scene_idx),
                                            format!("Sound Mode -> {title}"),
                                        );
                                    }
                                }
                            });
                        });
                        ui.add_space(14.0);
                    }
                }

                // 4. Equalizer Presets — exact table from EQ.json[caps.eq_table_index]
                if self.caps.supports_eq() {
                    let presets = eq_presets_for_index(self.caps.eq_table_index);
                    card_frame(ui, BG_CARD, |ui| {
                        ui.horizontal(|ui| {
                            show_icon(ui, Icon::SlidersHorizontal, 16.0, ACCENT_GOLD);
                            ui.label(
                                RichText::new("Equalizer")
                                    .size(15.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            if self.caps.supports_custom_eq() {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Customize EQ >")
                                                    .size(12.0)
                                                    .color(ACCENT_GOLD),
                                            )
                                            .fill(Color32::TRANSPARENT)
                                            .stroke(Stroke::NONE),
                                        )
                                        .clicked()
                                    {
                                        self.active_tab = NavTab::Equalizer;
                                    }
                                });
                            }
                        });
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                            let cols = presets.len().min(6).max(2) as f32;
                            let btn_w =
                                ((ui.available_width() - (cols - 1.0) * 6.0 - 2.0) / cols)
                                    .max(72.0);
                            for &(id, name) in presets {
                                let sel = self.eq_preset_id == id;
                                if pill_button_compact(ui, name, sel, btn_w).clicked() {
                                    self.eq_preset_id = id;
                                    self.send_cmd(
                                        cmd::EQ_PRESET_SET,
                                        payload_eq_preset(id),
                                        format!("EQ Preset -> {name}"),
                                    );
                                }
                            }
                        });
                    });
                    ui.add_space(14.0);
                }

                // 5. Ambient Lighting Quick Card — ONLY if device actually supports lighting!
                if self.caps.supports_lighting() {
                    card_frame(ui, BG_CARD, |ui| {
                        ui.horizontal(|ui| {
                            show_icon(ui, Icon::Sparkles, 16.0, ACCENT_LIME);
                            ui.label(
                                RichText::new("Ambient Lighting")
                                    .size(15.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.add_space(8.0);
                            if ui.checkbox(&mut self.light_enabled, "Enabled").changed() {
                                self.send_lighting_state();
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Lighting Studio >")
                                                .size(12.0)
                                                .color(ACCENT_LIME),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE),
                                    )
                                    .clicked()
                                {
                                    self.active_tab = NavTab::Lighting;
                                }
                            });
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let mode_name = LIGHT_MODES
                                .iter()
                                .find(|&&(id, _)| id == self.light_mode)
                                .map(|&(_, n)| n)
                                .unwrap_or("Solid Color");
                            ui.label(RichText::new(mode_name).size(13.0).color(TEXT_PRIMARY));
                            ui.add_space(14.0);
                            ui.label(RichText::new("Brightness").size(12.0).color(TEXT_MUTED));
                            ui.spacing_mut().slider_width =
                                (ui.available_width() - 56.0).max(100.0);
                            let mut br = self.light_brightness;
                            if ui
                                .add(egui::Slider::new(&mut br, 0..=100).show_value(false))
                                .changed()
                            {
                                self.light_brightness = br;
                                self.send_lighting_state();
                            }
                            ui.label(
                                RichText::new(format!("{}%", self.light_brightness))
                                    .size(12.0)
                                    .monospace()
                                    .color(ACCENT_GOLD),
                            );
                        });
                    });
                }
            });
        });
    }

    fn render_equalizer_tab(&mut self, ui: &mut Ui) {
        let presets = eq_presets_for_index(self.caps.eq_table_index);
        ui.horizontal(|ui| {
            show_icon(ui, Icon::SlidersHorizontal, 20.0, ACCENT_GOLD);
            ui.label(
                RichText::new("Equalizer")
                    .size(20.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            if self.caps.supports_custom_eq() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if pill_button(ui, "Apply Custom EQ", true, 130.0).clicked() {
                        self.send_custom_eq();
                    }
                    ui.add_space(8.0);
                    if pill_button(ui, "Reset Flat", false, 96.0).clicked() {
                        for b in &mut self.eq_bands {
                            b.gain_db = 0.0;
                            b.q = 1.0;
                            b.enabled = true;
                        }
                        self.send_cmd(cmd::CUSTOM_EQ_RESET, vec![0x01], "Reset Custom EQ");
                    }
                });
            }
        });

        ui.add_space(10.0);

        card_frame(ui, BG_CARD, |ui| {
            ui.horizontal_wrapped(|ui| {
                let cols = presets.len().min(6).max(2) as f32;
                let w = ((ui.available_width() - (cols - 1.0) * 8.0) / cols).max(100.0);
                for &(id, name) in presets {
                    let sel = self.eq_preset_id == id;
                    if pill_button_compact(ui, name, sel, w).clicked() {
                        self.eq_preset_id = id;
                        self.send_cmd(
                            cmd::EQ_PRESET_SET,
                            payload_eq_preset(id),
                            format!("EQ Preset -> {name}"),
                        );
                    }
                }
            });
        });

        if self.caps.supports_custom_eq() {
            ui.add_space(14.0);
            card_frame(ui, BG_CARD, |ui| {
                ui.label(
                    RichText::new("Parametric Frequency Response (20 Hz – 20 kHz)")
                        .size(13.5)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(8.0);
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 210.0), Sense::hover());
                draw_eq_curve(
                    ui.painter(),
                    rect,
                    &self.eq_bands,
                    self.bass_boost_db as f32,
                    false,
                );
            });

            ui.add_space(14.0);
            let band_count = self.eq_bands.len();
            let cols = if band_count <= 4 { 2 } else { 3 };
            let card_w =
                ((ui.available_width() - (cols as f32 - 1.0) * 12.0) / cols as f32).max(240.0);

            egui::Grid::new("eq_bands_grid")
                .num_columns(cols)
                .spacing(Vec2::new(12.0, 12.0))
                .show(ui, |ui| {
                    for (i, band) in self.eq_bands.iter_mut().enumerate() {
                        ui.vertical(|ui| {
                            ui.set_width(card_w);
                            card_frame(ui, BG_CARD_DARK, |ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut band.enabled, "");
                                    ui.label(
                                        RichText::new(format!("Band {}", i + 1))
                                            .size(14.0)
                                            .strong()
                                            .color(ACCENT_GOLD),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        egui::ComboBox::from_id_salt(format!("band_ft_{i}"))
                                            .width(105.0)
                                            .selected_text(band.filter_type.label())
                                            .show_ui(ui, |ui| {
                                                for ft in FilterType::ALL {
                                                    ui.selectable_value(
                                                        &mut band.filter_type,
                                                        ft,
                                                        ft.label(),
                                                    );
                                                }
                                            });
                                    });
                                });
                                ui.add_space(4.0);
                                ui.spacing_mut().slider_width = (card_w - 135.0).max(90.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Freq").size(12.0).color(TEXT_MUTED));
                                    ui.add(
                                        egui::Slider::new(
                                            &mut band.freq_hz,
                                            band.min_freq..=band.max_freq,
                                        )
                                        .logarithmic(true)
                                        .suffix(" Hz")
                                        .max_decimals(0),
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Gain").size(12.0).color(TEXT_MUTED));
                                    ui.add(
                                        egui::Slider::new(&mut band.gain_db, -6.0..=6.0)
                                            .step_by(0.5)
                                            .suffix(" dB")
                                            .max_decimals(1),
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Q   ").size(12.0).color(TEXT_MUTED));
                                    ui.add(
                                        egui::Slider::new(&mut band.q, 0.5..=2.0)
                                            .step_by(0.1)
                                            .max_decimals(1),
                                    );
                                });
                            });
                        });
                        if (i + 1) % cols == 0 {
                            ui.end_row();
                        }
                    }
                });
        }
    }

    fn render_lighting_tab(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            show_icon(ui, Icon::Sparkles, 20.0, ACCENT_LIME);
            ui.label(
                RichText::new("Ambient Lighting")
                    .size(20.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if pill_button(ui, "Reset Lighting", false, 118.0).clicked() {
                    self.light_enabled = true;
                    self.light_mode = 0x01;
                    self.light_rgb = [0xF2, 0xB3, 0x75];
                    self.light_brightness = 80;
                    self.light_speed = 6;
                    self.send_cmd(cmd::AMBIENT_LIGHT_RESET, vec![], "Reset ambient lighting");
                }
            });
        });

        ui.add_space(10.0);

        let total_w = ui.available_width();
        let left_w = (total_w * 0.44).clamp(320.0, 460.0);
        let right_w = (total_w - left_w - 16.0).max(300.0);

        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(left_w);
                card_frame(ui, BG_CARD, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Color & Intensity")
                                .size(14.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.checkbox(&mut self.light_enabled, "Power").changed() {
                                self.send_lighting_state();
                            }
                        });
                    });
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        for &(r, g, b) in LIGHT_SWATCHES {
                            let selected = self.light_rgb == [r, g, b];
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(30.0, 30.0), Sense::click());
                            ui.painter().circle_filled(
                                rect.center(),
                                12.0,
                                Color32::from_rgb(r, g, b),
                            );
                            if selected {
                                ui.painter().circle_stroke(
                                    rect.center(),
                                    14.5,
                                    Stroke::new(2.0_f32, TEXT_PRIMARY),
                                );
                            }
                            if resp.clicked() {
                                self.light_rgb = [r, g, b];
                                self.light_enabled = true;
                                self.send_lighting_state();
                            }
                        }
                    });
                    ui.add_space(10.0);
                    ui.spacing_mut().slider_width = (ui.available_width() - 120.0).max(120.0);
                    let mut rgb_changed = false;
                    for (ch, label) in [(0, "Red  "), (1, "Green"), (2, "Blue ")] {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(label).size(12.5).color(TEXT_MUTED));
                            if ui
                                .add(egui::Slider::new(&mut self.light_rgb[ch], 0..=255))
                                .changed()
                            {
                                rgb_changed = true;
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Bright").size(12.5).color(TEXT_MUTED));
                        if ui
                            .add(egui::Slider::new(&mut self.light_brightness, 0..=100).suffix("%"))
                            .changed()
                        {
                            rgb_changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Speed").size(12.5).color(TEXT_MUTED));
                        if ui
                            .add(egui::Slider::new(&mut self.light_speed, 0..=10))
                            .changed()
                        {
                            rgb_changed = true;
                        }
                    });
                    if rgb_changed {
                        self.light_enabled = true;
                        self.send_lighting_state();
                    }
                });
            });

            ui.add_space(16.0);

            ui.vertical(|ui| {
                ui.set_width(right_w);
                card_frame(ui, BG_CARD, |ui| {
                    ui.label(
                        RichText::new("Effect Presets")
                            .size(14.5)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(8.0);
                    let btn_w = ((ui.available_width() - 24.0) / 3.0).max(110.0);
                    ui.horizontal_wrapped(|ui| {
                        for &(id, name) in LIGHT_MODES {
                            let sel = self.light_mode == id && (self.light_enabled || id == 0x0C);
                            if pill_button(ui, name, sel, btn_w).clicked() {
                                self.light_mode = id;
                                self.light_enabled = id != 0x0C;
                                self.send_lighting_state();
                            }
                        }
                    });
                });

                if self.caps.ambient_light_timer || self.caps.smart_light {
                    ui.add_space(14.0);
                    card_frame(ui, BG_CARD, |ui| {
                        if self.caps.ambient_light_timer {
                            ui.label(
                                RichText::new("Auto-Off Timer")
                                    .size(14.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                for &(val, label) in &[(0u8, "Never"), (1, "5 min"), (2, "10 min")]
                                {
                                    if pill_button(ui, label, self.light_auto_off == val, 92.0)
                                        .clicked()
                                    {
                                        self.light_auto_off = val;
                                        self.send_cmd(
                                            cmd::LIGHT_TIMER_SET,
                                            vec![val],
                                            format!("Light auto-off -> {label}"),
                                        );
                                    }
                                }
                            });
                        }
                        if self.caps.smart_light {
                            ui.add_space(10.0);
                            if ui.checkbox(&mut self.smart_lighting, "Smart Lighting").changed() {
                                let on = self.smart_lighting;
                                self.send_cmd(
                                    cmd::SMART_LIGHT_SET,
                                    vec![u8::from(on)],
                                    format!("Smart lighting -> {on}"),
                                );
                            }
                        }
                    });
                }
            });
        });
    }

    fn render_settings_tab(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            show_icon(ui, Icon::Settings, 20.0, ACCENT_GOLD);
            ui.label(
                RichText::new("Settings")
                    .size(20.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
        });
        ui.add_space(10.0);

        // App Preferences (persisted across launches)
        card_frame(ui, BG_CARD, |ui| {
            ui.horizontal(|ui| {
                show_icon(ui, Icon::Settings, 16.0, ACCENT_GOLD);
                ui.label(
                    RichText::new("App Preferences")
                        .size(14.5)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
            });
            ui.add_space(8.0);
            let mut changed = false;
            if ui
                .checkbox(&mut self.prefs.autostart_on_login, "Start on Login")
                .changed()
            {
                changed = true;
                if let Err(err) = apply_autostart(self.prefs.autostart_on_login) {
                    self.last_error = Some(err);
                    self.prefs.autostart_on_login = !self.prefs.autostart_on_login;
                } else {
                    self.status_toast = if self.prefs.autostart_on_login {
                        "Start on Login enabled".to_string()
                    } else {
                        "Start on Login disabled".to_string()
                    };
                }
            }
            if ui
                .checkbox(&mut self.prefs.minimize_to_tray, "Minimize to Tray")
                .changed()
            {
                changed = true;
            }
            if ui
                .checkbox(
                    &mut self.prefs.connect_usb_on_startup,
                    "Connect USB on Startup",
                )
                .changed()
            {
                changed = true;
            }
            if ui
                .checkbox(
                    &mut self.prefs.connect_bluetooth_on_startup,
                    "Connect Bluetooth on Startup",
                )
                .changed()
            {
                changed = true;
            }
            if ui
                .checkbox(&mut self.prefs.developer_mode, "Developer Mode")
                .changed()
            {
                changed = true;
            }
            if changed {
                self.prefs.save();
            }
        });

        if self.connected.is_none() {
            ui.add_space(14.0);
            card_frame(ui, BG_CARD_DARK, |ui| {
                ui.label(
                    RichText::new("Connect an Edifier device to view device-specific settings.")
                        .size(13.0)
                        .color(TEXT_MUTED),
                );
            });
            return;
        }

        ui.add_space(14.0);

        let total_w = ui.available_width();
        let col_w = ((total_w - 16.0) * 0.5).max(320.0);

        ui.horizontal_top(|ui| {
            // Left Column: Power Timers & Identity/Utilities (only supported ones!)
            ui.vertical(|ui| {
                ui.set_width(col_w);

                if self.caps.auto_shutdown_timer || self.caps.idle_auto_shutdown {
                    card_frame(ui, BG_CARD, |ui| {
                        ui.horizontal(|ui| {
                            show_icon(ui, Icon::Clock, 16.0, ACCENT_GOLD);
                            ui.label(
                                RichText::new("Power & Auto Shutdown")
                                    .size(14.5)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                        });
                        if self.caps.auto_shutdown_timer {
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                let btn_w = ((ui.available_width() - 32.0) / 4.0).max(74.0);
                                for &(mins, label) in SHUTDOWN_TIMERS {
                                    let sel = self.auto_shutdown_min == mins;
                                    if pill_button(ui, label, sel, btn_w).clicked() {
                                        self.auto_shutdown_min = mins;
                                        if mins == 0 {
                                            self.send_cmd(
                                                cmd::AUTO_SHUTDOWN_CANCEL,
                                                vec![],
                                                "Auto-shutdown disabled",
                                            );
                                        } else {
                                            self.send_cmd(
                                                cmd::AUTO_SHUTDOWN_SET,
                                                payload_auto_shutdown(mins),
                                                format!("Auto-shutdown -> {mins} min"),
                                            );
                                        }
                                    }
                                }
                            });
                        }
                        if self.caps.idle_auto_shutdown {
                            ui.add_space(10.0);
                            if ui
                                .checkbox(&mut self.idle_power_off, "Auto Power Off When Idle")
                                .changed()
                            {
                                let on = self.idle_power_off;
                                self.send_cmd(
                                    cmd::IDLE_POWER_OFF_SET,
                                    vec![u8::from(on)],
                                    format!("Idle power-off -> {on}"),
                                );
                            }
                        }
                    });
                    ui.add_space(14.0);
                }

                if self.caps.supports_rename()
                    || self.caps.time_calibration
                    || self.caps.clear_pairing
                    || self.caps.sound_space
                {
                    card_frame(ui, BG_CARD, |ui| {
                        ui.label(
                            RichText::new("Device Utilities")
                                .size(14.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        if self.caps.supports_rename() {
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Bluetooth Name")
                                        .size(12.5)
                                        .color(TEXT_MUTED),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.device_name_edit)
                                        .desired_width(180.0),
                                );
                                if pill_button(ui, "Rename", true, 76.0).clicked() {
                                    let bytes = self.device_name_edit.as_bytes().to_vec();
                                    let name = self.device_name_edit.clone();
                                    self.send_cmd(
                                        cmd::NAME_SET,
                                        bytes,
                                        format!("Renamed to {name}"),
                                    );
                                }
                            });
                        }
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            if self.caps.time_calibration
                                && pill_button(ui, "Sync Device Clock", false, 136.0).clicked()
                            {
                                let ts = SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .map(|d| d.as_secs() as u32)
                                    .unwrap_or(0);
                                self.send_cmd(
                                    cmd::TIME_SYNC,
                                    ts.to_be_bytes().to_vec(),
                                    "Synced system clock",
                                );
                            }
                            if self.caps.clear_pairing
                                && pill_button(ui, "Clear BT Pairing", false, 128.0).clicked()
                            {
                                self.send_cmd(
                                    cmd::CLEAR_PAIRING,
                                    vec![],
                                    "Cleared Bluetooth pairing list",
                                );
                            }
                            if self.caps.sound_space
                                && pill_button(ui, "Calibrate Head Track", false, 148.0).clicked()
                            {
                                self.send_cmd(
                                    cmd::HEAD_CALIBRATION,
                                    vec![0x01],
                                    "Calibrated head tracking",
                                );
                            }
                        });
                    });
                }
            });

            ui.add_space(16.0);

            // Right Column: Prompt Tones, Mic/Spatial, Maintenance (only supported!)
            ui.vertical(|ui| {
                ui.set_width(col_w);

                if self.caps.supports_prompt_tones() {
                    card_frame(ui, BG_CARD, |ui| {
                        ui.horizontal(|ui| {
                            show_icon(ui, Icon::Bell, 16.0, ACCENT_GOLD);
                            ui.label(
                                RichText::new("Prompt Tones")
                                    .size(14.5)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            if self.caps.beep_volume {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("Level {}/15", self.prompt_level))
                                            .size(12.0)
                                            .monospace()
                                            .color(ACCENT_GOLD),
                                    );
                                });
                            }
                        });
                        if self.caps.beep_volume {
                            ui.add_space(6.0);
                            ui.spacing_mut().slider_width = ui.available_width() - 12.0;
                            let mut lvl = self.prompt_level;
                            if ui
                                .add(egui::Slider::new(&mut lvl, 0..=15).show_value(false))
                                .changed()
                            {
                                self.prompt_level = lvl;
                                self.send_cmd(
                                    cmd::PROMPT_LEVEL_SET,
                                    payload_prompt_level(lvl),
                                    format!("Prompt volume -> {lvl}"),
                                );
                            }
                        }
                        if self.caps.beep_setting || self.caps.beep_switch {
                            ui.add_space(8.0);
                            if ui
                                .checkbox(&mut self.tone_power, "Power On / Off chime")
                                .changed()
                            {
                                let v = self.tone_power;
                                self.send_cmd(
                                    cmd::PROMPT_TONE_SET,
                                    payload_prompt_tone_toggle(0x01, 0x01, v),
                                    format!("Power tone -> {v}"),
                                );
                            }
                            if ui
                                .checkbox(&mut self.tone_bt, "Bluetooth connection alert")
                                .changed()
                            {
                                let v = self.tone_bt;
                                self.send_cmd(
                                    cmd::PROMPT_TONE_SET,
                                    payload_prompt_tone_toggle(0x01, 0x02, v),
                                    format!("Bluetooth tone -> {v}"),
                                );
                            }
                            if self.caps.supports_lighting()
                                && ui
                                    .checkbox(&mut self.tone_light, "Lighting effect tone")
                                    .changed()
                            {
                                let v = self.tone_light;
                                self.send_cmd(
                                    cmd::PROMPT_TONE_SET,
                                    payload_prompt_tone_toggle(0x01, 0x03, v),
                                    format!("Light tone -> {v}"),
                                );
                            }
                            if ui.checkbox(&mut self.tone_mode, "Mode change prompt").changed() {
                                let v = self.tone_mode;
                                self.send_cmd(
                                    cmd::PROMPT_TONE_SET,
                                    payload_prompt_tone_toggle(0x01, 0x04, v),
                                    format!("Mode tone -> {v}"),
                                );
                            }
                        }
                    });
                    ui.add_space(14.0);
                }

                if self.caps.microphone || self.caps.sound_space {
                    card_frame(ui, BG_CARD, |ui| {
                        ui.horizontal(|ui| {
                            show_icon(ui, Icon::Mic, 16.0, ACCENT_GOLD);
                            ui.label(
                                RichText::new("Microphone & Spatial Audio")
                                    .size(14.5)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                        });
                        ui.add_space(6.0);
                        if self.caps.microphone {
                            if ui
                                .checkbox(&mut self.mic_muted, "Mute Hardware Microphone")
                                .changed()
                            {
                                let v = self.mic_muted;
                                self.send_cmd(
                                    cmd::MIC_STATUS_SET,
                                    vec![0x01, u8::from(v)],
                                    format!("Mic mute -> {v}"),
                                );
                            }
                            if ui
                                .checkbox(&mut self.mic_sidetone, "Microphone Monitoring")
                                .changed()
                            {
                                let v = self.mic_sidetone;
                                self.send_cmd(
                                    cmd::MIC_STATUS_SET,
                                    vec![0x02, u8::from(v)],
                                    format!("Mic monitoring -> {v}"),
                                );
                            }
                        }
                        if self.caps.sound_space {
                            if ui
                                .checkbox(&mut self.head_tracking, "Spatial Audio Head Tracking")
                                .changed()
                            {
                                let v = self.head_tracking;
                                self.send_cmd(
                                    cmd::HEAD_TRACKING,
                                    vec![u8::from(v)],
                                    format!("Head tracking -> {v}"),
                                );
                            }
                        }
                    });
                    ui.add_space(14.0);
                }

                if self.caps.device_off || self.caps.factory_reset {
                    card_frame(ui, BG_CARD_DARK, |ui| {
                        ui.horizontal(|ui| {
                            show_icon(ui, Icon::Power, 16.0, ACCENT_RED);
                            ui.label(
                                RichText::new("Maintenance")
                                    .size(14.5)
                                    .strong()
                                    .color(ACCENT_RED),
                            );
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if self.caps.device_off
                                && danger_button(ui, "Power Off Device", 136.0).clicked()
                            {
                                self.send_cmd(cmd::POWER_OFF, vec![], "Powered off device");
                            }
                            if self.caps.factory_reset {
                                ui.add_space(8.0);
                                if danger_button(ui, "Factory Reset", 120.0).clicked() {
                                    self.send_cmd(
                                        cmd::FACTORY_RESET,
                                        vec![],
                                        "Sent factory reset",
                                    );
                                }
                            }
                        });
                    });
                }
            });
        });
    }

    fn render_monitor_tab(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            show_icon(ui, Icon::Terminal, 20.0, ACCENT_GOLD);
            ui.label(
                RichText::new("HID / BLE Protocol Monitor")
                    .size(20.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_action_button(ui, Icon::Trash, "Clear Log", TEXT_PRIMARY).clicked() {
                    self.packet_log.clear();
                }
                if self.connected.is_some() {
                    ui.add_space(8.0);
                    if pill_button(ui, "Re-query D8", true, 110.0).clicked() {
                        self.send_cmd(cmd::DEVICE_CAPS_QUERY, vec![], "Manual CM_D8 query");
                    }
                }
            });
        });

        ui.add_space(10.0);

        if self.caps.loaded {
            card_frame(ui, BG_CARD, |ui| {
                ui.label(
                    RichText::new(format!(
                        "CM_D8 Capabilities Raw ({} bytes) · ANC table={:?} · Scene table={:?} · EQ table=0x{:02X}",
                        self.caps.raw_bytes.len(),
                        self.anc_table_index,
                        self.scene_table_index,
                        self.caps.eq_table_index
                    ))
                    .size(12.0)
                    .color(ACCENT_LIME),
                );
                ui.label(
                    RichText::new(format_hex(&self.caps.raw_bytes))
                        .monospace()
                        .size(11.0)
                        .color(TEXT_MUTED),
                );
            });
            ui.add_space(12.0);
        }

        card_frame(ui, BG_CARD, |ui| {
            ui.label(
                RichText::new("Live Wire Frames (TX / RX)")
                    .size(13.0)
                    .strong()
                    .color(ACCENT_GOLD),
            );
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .id_salt("hid_log_scroll")
                .max_height(260.0)
                .show(ui, |ui| {
                    if self.packet_log.is_empty() {
                        ui.label(RichText::new("No packets recorded yet.").color(TEXT_MUTED));
                    }
                    for entry in self.packet_log.iter().rev() {
                        let dir_color = if entry.direction == "TX" {
                            ACCENT_GOLD
                        } else {
                            ACCENT_LIME
                        };
                        let tr_tag = match entry.transport {
                            TransportKind::Usb => "USB",
                            TransportKind::Bluetooth => "BLE",
                        };
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{:6.2}s {tr_tag}", entry.timestamp_s))
                                    .monospace()
                                    .size(11.0)
                                    .color(TEXT_MUTED),
                            );
                            ui.label(
                                RichText::new(format!("{:2}", entry.direction))
                                    .monospace()
                                    .strong()
                                    .size(11.0)
                                    .color(dir_color),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "0x{:02X} {:22}",
                                    entry.cmd_index, entry.cmd_label
                                ))
                                .monospace()
                                .size(11.0)
                                .color(TEXT_PRIMARY),
                            );
                            ui.label(
                                RichText::new(&entry.raw_hex)
                                    .monospace()
                                    .size(11.0)
                                    .color(TEXT_MUTED),
                            );
                        });
                    }
                });
        });

        ui.add_space(14.0);

        card_frame(ui, BG_CARD, |ui| {
            ui.label(
                RichText::new(format!(
                    "Known USB Device Catalog (VID 0x{:04X})",
                    EDIFIER_VID
                ))
                .size(13.5)
                .strong()
                .color(TEXT_PRIMARY),
            );
            ui.add_space(6.0);
            egui::Grid::new("supported_catalog")
                .striped(true)
                .spacing(Vec2::new(22.0, 5.0))
                .show(ui, |ui| {
                    for h in ["Model", "VID", "PID", "Type"] {
                        ui.label(RichText::new(h).strong().size(12.0).color(ACCENT_GOLD));
                    }
                    ui.end_row();
                    for p in SUPPORTED_PRODUCTS {
                        ui.label(RichText::new(p.name).size(12.0).color(TEXT_PRIMARY));
                        ui.label(
                            RichText::new(format!("0x{:04X}", p.vid))
                                .monospace()
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                        ui.label(
                            RichText::new(format!("0x{:04X}", p.pid))
                                .monospace()
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                        ui.label(
                            RichText::new(format!("{:?}", p.kind))
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                        ui.end_row();
                    }
                });
        });
    }
}

// ============================================================================
// Reusable UI Helpers
// ============================================================================

fn card_frame<R>(ui: &mut Ui, fill: Color32, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(10))
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

fn status_pill(ui: &mut Ui, text: &str, dot: Color32, fill: Color32) {
    let font = FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font, TEXT_PRIMARY);
    let pill_w = galley.size().x + 30.0;
    let pill_h = 28.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(pill_w, pill_h), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(14),
        fill,
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .circle_filled(Pos2::new(rect.left() + 12.0, rect.center().y), 4.0, dot);
    ui.painter().galley(
        Pos2::new(rect.left() + 22.0, rect.center().y - galley.size().y * 0.5),
        galley,
        TEXT_PRIMARY,
    );
}

fn icon_action_button(ui: &mut Ui, icon: Icon, label: &str, tint: Color32) -> egui::Response {
    let font = FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, TEXT_PRIMARY);
    let w = galley.size().x + 42.0;
    let h = 32.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let bg = if resp.hovered() {
        Color32::from_rgb(0x32, 0x35, 0x3F)
    } else {
        BG_CARD
    };
    let border = if resp.hovered() {
        Stroke::new(1.0_f32, ACCENT_GOLD)
    } else {
        Stroke::new(1.0_f32, BORDER_UNSELECTED)
    };
    ui.painter()
        .rect(rect, CornerRadius::same(6), bg, border, egui::StrokeKind::Inside);
    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 18.0, rect.center().y),
        Vec2::splat(15.0),
    );
    icon.image(15.0, tint).paint_at(ui, icon_rect);
    ui.painter().galley(
        Pos2::new(rect.left() + 31.0, rect.center().y - galley.size().y * 0.5),
        galley,
        TEXT_PRIMARY,
    );
    resp
}

fn meta_chip(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.label(RichText::new(label).size(11.0).color(TEXT_MUTED));
        ui.label(
            RichText::new(value)
                .size(11.5)
                .monospace()
                .color(TEXT_PRIMARY),
        );
    });
}

fn pill_button(ui: &mut Ui, label: &str, selected: bool, min_w: f32) -> egui::Response {
    let fill = if selected { BG_SELECTED } else { BG_CONTROL };
    let border = if selected {
        Stroke::new(1.2_f32, ACCENT_GOLD)
    } else {
        Stroke::new(1.0_f32, BORDER_UNSELECTED)
    };
    let text_color = if selected { ACCENT_GOLD } else { TEXT_PRIMARY };
    let btn = egui::Button::new(RichText::new(label).size(12.5).color(text_color))
        .fill(fill)
        .stroke(border)
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(min_w, 32.0));
    ui.add(btn)
}

fn pill_button_compact(ui: &mut Ui, label: &str, selected: bool, width: f32) -> egui::Response {
    let fill = if selected { BG_SELECTED } else { BG_CONTROL };
    let border = if selected {
        Stroke::new(1.2_f32, ACCENT_GOLD)
    } else {
        Stroke::new(1.0_f32, BORDER_UNSELECTED)
    };
    let text_color = if selected { ACCENT_GOLD } else { TEXT_PRIMARY };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
    let bg = if resp.hovered() && !selected {
        Color32::from_rgb(0x4A, 0x4B, 0x50)
    } else {
        fill
    };
    ui.painter()
        .rect(rect, CornerRadius::same(6), bg, border, egui::StrokeKind::Inside);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        text_color,
    );
    resp
}

fn danger_button(ui: &mut Ui, label: &str, min_w: f32) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).size(12.5).color(ACCENT_RED))
        .fill(Color32::from_rgb(0x33, 0x21, 0x24))
        .stroke(Stroke::new(1.0_f32, ACCENT_RED))
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(min_w, 32.0));
    ui.add(btn)
}

fn mode_tile(ui: &mut Ui, icon: Icon, title: &str, selected: bool, w: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 46.0), Sense::click());
    let fill = if selected {
        BG_SELECTED
    } else if resp.hovered() {
        Color32::from_rgb(0x32, 0x34, 0x3C)
    } else {
        BG_CARD_DARK
    };
    let stroke = if selected {
        Stroke::new(1.3_f32, ACCENT_GOLD)
    } else {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    };
    let col = if selected { ACCENT_GOLD } else { TEXT_PRIMARY };
    ui.painter()
        .rect(rect, CornerRadius::same(8), fill, stroke, egui::StrokeKind::Inside);

    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 20.0, rect.center().y),
        Vec2::splat(16.0),
    );
    icon.image(16.0, col).paint_at(ui, icon_rect);

    ui.painter().text(
        Pos2::new(rect.left() + 36.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(13.0),
        col,
    );
    resp
}

fn draw_eq_curve(
    painter: &egui::Painter,
    rect: Rect,
    bands: &[EqBand],
    bass_boost_db: f32,
    compact: bool,
) {
    painter.rect(
        rect,
        CornerRadius::same(8),
        BG_CARD_DARK,
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );

    let pad_l = if compact { 12.0 } else { 36.0 };
    let pad_r = 14.0;
    let pad_t = if compact { 10.0 } else { 14.0 };
    let pad_b = if compact { 12.0 } else { 24.0 };
    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + pad_l, rect.top() + pad_t),
        Pos2::new(rect.right() - pad_r, rect.bottom() - pad_b),
    );

    let log_min = 20.0_f64.log10();
    let log_max = 20_000.0_f64.log10();
    let x_for_freq = |f: f64| -> f32 {
        let t = ((f.log10() - log_min) / (log_max - log_min)).clamp(0.0, 1.0) as f32;
        plot.left() + t * plot.width()
    };
    let y_for_db = |db: f64| -> f32 {
        let t = ((db + 10.0) / 20.0).clamp(0.0, 1.0) as f32;
        plot.bottom() - t * plot.height()
    };

    for db in [-6.0, 0.0, 6.0] {
        let y = y_for_db(db);
        let col = if db == 0.0 {
            Color32::from_rgb(0x4A, 0x4E, 0x5A)
        } else {
            Color32::from_rgb(0x2D, 0x30, 0x38)
        };
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0_f32, col),
        );
        if !compact {
            painter.text(
                Pos2::new(plot.left() - 6.0, y),
                Align2::RIGHT_CENTER,
                format!("{:+.0}", db),
                FontId::monospace(10.0),
                TEXT_MUTED,
            );
        }
    }

    let freq_ticks: &[(f64, &str)] = if compact {
        &[(100.0, ""), (1000.0, ""), (10000.0, "")]
    } else {
        &[
            (31.0, "31"),
            (63.0, "63"),
            (125.0, "125"),
            (250.0, "250"),
            (500.0, "500"),
            (1000.0, "1k"),
            (2000.0, "2k"),
            (4000.0, "4k"),
            (8000.0, "8k"),
            (16000.0, "16k"),
        ]
    };
    for &(f, lbl) in freq_ticks {
        let x = x_for_freq(f);
        painter.line_segment(
            [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
            Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x2C, 0x34)),
        );
        if !compact {
            painter.text(
                Pos2::new(x, plot.bottom() + 11.0),
                Align2::CENTER_CENTER,
                lbl,
                FontId::monospace(10.0),
                TEXT_MUTED,
            );
        }
    }

    let curve = compute_frequency_curve(bands, bass_boost_db, 140);
    let pts: Vec<Pos2> = curve
        .iter()
        .map(|&(f, db)| Pos2::new(x_for_freq(f), y_for_db(db)))
        .collect();

    let zero_y = y_for_db(0.0);
    for w in pts.windows(2) {
        let poly = vec![
            w[0],
            w[1],
            Pos2::new(w[1].x, zero_y),
            Pos2::new(w[0].x, zero_y),
        ];
        painter.add(Shape::convex_polygon(
            poly,
            Color32::from_rgba_unmultiplied(0xF2, 0xB3, 0x75, 28),
            Stroke::NONE,
        ));
    }

    painter.add(Shape::line(pts, Stroke::new(2.4_f32, ACCENT_GOLD)));

    for band in bands {
        let bx = x_for_freq(band.freq_hz as f64);
        let by = y_for_db(if band.enabled {
            band.gain_db as f64
        } else {
            0.0
        });
        let node_col = if band.enabled { ACCENT_LIME } else { TEXT_MUTED };
        painter.circle(
            Pos2::new(bx, by),
            if compact { 3.5 } else { 5.5 },
            BG_CARD_DARK,
            Stroke::new(2.0_f32, node_col),
        );
    }
}
