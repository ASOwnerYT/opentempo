//! Cross-platform USB HID discovery and Edifier device transport via `hidapi`.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crate::protocol::{
    build_hid_frame, cmd, command_name, format_hex, infer_device_kind, lookup_product,
    parse_hid_frame, CHANNEL_PRIMARY, D8Capabilities, DeviceKind, EDIFIER_VID, EncryptionMode,
    HID_REPORT_LEN, HID_USAGE_PAGE_FALLBACK, HID_USAGE_PAGE_PRIMARY, ParsedFrame,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportKind {
    Usb,
    Bluetooth,
}

#[derive(Debug, Clone)]
pub struct DiscoveredDevice {
    pub id: String,
    pub transport: TransportKind,
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    pub usage_page: u16,
    pub kind: DeviceKind,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct PacketLogEntry {
    pub timestamp_s: f64,
    pub transport: TransportKind,
    pub direction: &'static str, // "TX" or "RX"
    pub cmd_index: u8,
    pub cmd_label: &'static str,
    pub raw_hex: String,
    pub note: String,
}

#[derive(Debug, Clone)]
pub enum DeviceTelemetry {
    Encryption(EncryptionMode),
    Capabilities(D8Capabilities),
    FirmwareVersion(String),
    MacAddress(String),
    DeviceName(String),
    Volume { max: u8, current: u8 },
    Battery(u8),
    Anc { anc_index: u8, rr: u8, ambient_db: Option<i8> },
    EqPreset(u8),
    SoundMode { rr: u8, scene_index: u8 },
    AutoShutdown(u16),
    PromptLevel(u8),
    Bass(i8),
    IdlePowerOff(bool),
    AmbientLight {
        mode: u8,
        r: u8,
        g: u8,
        b: u8,
        brightness: u8,
        speed: u8,
    },
}

#[derive(Debug, Clone)]
pub enum TransportEvent {
    ScanComplete {
        transport: TransportKind,
        devices: Vec<DiscoveredDevice>,
        error: Option<String>,
    },
    Connected {
        device: DiscoveredDevice,
        encryption: EncryptionMode,
    },
    Disconnected {
        transport: TransportKind,
        reason: String,
    },
    PacketLog(PacketLogEntry),
    Telemetry(DeviceTelemetry),
}

pub enum UsbCommand {
    Rescan,
    ConnectId(String),
    Disconnect,
    SendRaw {
        channel: u8,
        cmd_index: u8,
        payload: Vec<u8>,
        note: String,
    },
    Shutdown,
}

/// Synchronously enumerate connected Edifier USB HID devices (`VID == 0x2D99`).
pub fn enumerate_edifier_hid() -> Result<Vec<DiscoveredDevice>, String> {
    let api = hidapi::HidApi::new().map_err(|e| format!("HID init failed: {e}"))?;
    let mut best_by_key: HashMap<(u16, String), DiscoveredDevice> = HashMap::new();

    for info in api.device_list() {
        if info.vendor_id() != EDIFIER_VID {
            continue;
        }
        let usage_page = info.usage_page();
        let priority = match usage_page {
            HID_USAGE_PAGE_PRIMARY => 3,
            HID_USAGE_PAGE_FALLBACK => 2,
            0 => 1,
            _ => 0,
        };
        if priority == 0 {
            continue;
        }

        let path = info.path().to_string_lossy().into_owned();
        let pid = info.product_id();
        let serial = info.serial_number().unwrap_or("").to_string();
        let product_name = info
            .product_string()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string())
            .or_else(|| lookup_product(EDIFIER_VID, pid).map(|p| p.name.to_string()))
            .unwrap_or_else(|| format!("Edifier USB (0x{:04X})", pid));
        let kind = infer_device_kind(&product_name, pid);

        let key = (pid, serial);
        let replace = match best_by_key.get(&key) {
            None => true,
            Some(existing) => {
                let existing_prio = match existing.usage_page {
                    HID_USAGE_PAGE_PRIMARY => 3,
                    HID_USAGE_PAGE_FALLBACK => 2,
                    _ => 1,
                };
                priority > existing_prio
            }
        };
        if replace {
            best_by_key.insert(
                key,
                DiscoveredDevice {
                    id: path,
                    transport: TransportKind::Usb,
                    name: product_name,
                    vid: EDIFIER_VID,
                    pid,
                    usage_page,
                    kind,
                },
            );
        }
    }

    let mut list: Vec<_> = best_by_key.into_values().collect();
    list.sort_by_key(|d| d.pid);
    Ok(list)
}

/// Read-only CLI diagnostic probe for the first connected USB device (`--probe`).
pub fn probe_first_usb_device() -> Result<(), String> {
    let devs = enumerate_edifier_hid()?;
    let Some(first) = devs.first() else {
        println!("No Edifier USB HID devices found (VID 0x2D99).");
        return Ok(());
    };
    println!(
        "Probing {} (VID=0x{:04X} PID=0x{:04X} UsagePage=0x{:04X})...",
        first.name, first.vid, first.pid, first.usage_page
    );

    let api = hidapi::HidApi::new().map_err(|e| format!("{e}"))?;
    let cpath = std::ffi::CString::new(first.id.as_str()).map_err(|e| format!("{e}"))?;
    let dev = api.open_path(&cpath).map_err(|e| format!("{e}"))?;
    let mut enc = EncryptionMode::None;

    let send_and_read = |dev: &hidapi::HidDevice,
                         enc: &mut EncryptionMode,
                         c: u8,
                         label: &str| {
        let tx = build_hid_frame(CHANNEL_PRIMARY, c, &[], *enc);
        if let Err(e) = dev.write(&tx) {
            println!("  TX 0x{:02X} ({label}) write err: {e}", c);
            return None;
        }
        let deadline = Instant::now() + Duration::from_millis(350);
        let mut buf = [0u8; HID_REPORT_LEN];
        while Instant::now() < deadline {
            match dev.read_timeout(&mut buf, 50) {
                Ok(n) if n >= 7 => {
                    if let Some(parsed) = parse_hid_frame(&buf[..n], *enc) {
                        if parsed.cmd_index == cmd::BASE_INFO_QUERY && parsed.payload.len() >= 4 {
                            *enc = EncryptionMode::from_byte(parsed.payload[1]);
                        }
                        println!(
                            "  RX 0x{:02X} ({:22}) len={:2} crc={} payload={}",
                            parsed.cmd_index,
                            command_name(parsed.cmd_index),
                            parsed.payload.len(),
                            parsed.crc_valid,
                            format_hex(&parsed.payload)
                        );
                        if parsed.cmd_index == c {
                            return Some(parsed);
                        }
                    }
                }
                _ => {}
            }
        }
        println!("  TX 0x{:02X} ({label}) -> no reply", c);
        None
    };

    // 1. Handshake base info first (sets encryption!)
    let _ = send_and_read(&dev, &mut enc, cmd::BASE_INFO_QUERY, "Base Info");
    println!("  Negotiated encryption: {}", enc.label());

    // 2. Query D8 capabilities
    if let Some(d8) = send_and_read(&dev, &mut enc, cmd::DEVICE_CAPS_QUERY, "D8 Capabilities") {
        let caps = D8Capabilities::parse(&d8.payload);
        println!("  Decoded D8 capabilities:");
        println!("    has_anc={} (b0_anc={}) | sound_scene={} | eq_table=0x{:02X}", caps.has_anc, caps.anc_value, caps.sound_scene_mode, caps.eq_table_index);
        println!("    lighting={} (amb={} eff={} col={} smart={})", caps.supports_lighting(), caps.ambient_light, caps.light_effect, caps.light_color_settings, caps.smart_light);
        println!("    volume={} | battery={} | input_source={} | bass={} | mic={} | head_track={}", caps.volume_settings, caps.show_battery, caps.input_source, caps.bass_adjust, caps.microphone, caps.sound_space);
        println!("    auto_shutdown={} | idle_off={} | prompt_tones={} | clear_pair={} | rename={} | power_off={} | reset={}", caps.auto_shutdown_timer, caps.idle_auto_shutdown, caps.supports_prompt_tones(), caps.clear_pairing, caps.supports_rename(), caps.device_off, caps.factory_reset);
    }

    // 3. Query core states
    for (c, name) in [
        (cmd::VERSION_QUERY, "Version"),
        (cmd::MAC_QUERY, "MAC"),
        (cmd::NAME_QUERY, "Name"),
        (cmd::BATTERY_QUERY, "Battery"),
        (cmd::VOLUME_QUERY, "Volume"),
        (cmd::ANC_QUERY, "ANC"),
        (cmd::SOUND_MODE_QUERY, "Sound Mode"),
        (cmd::EQ_PRESET_QUERY, "EQ Preset"),
        (cmd::AUTO_SHUTDOWN_QUERY, "Auto Shutdown"),
        (cmd::PROMPT_LEVEL_QUERY, "Prompt Level"),
    ] {
        let _ = send_and_read(&dev, &mut enc, c, name);
    }
    Ok(())
}

pub struct UsbWorkerHandle {
    tx: Sender<UsbCommand>,
}

impl UsbWorkerHandle {
    pub fn spawn(evt_tx: Sender<TransportEvent>, start_time: Instant, auto_scan: bool) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<UsbCommand>();
        thread::spawn(move || usb_worker_loop(cmd_rx, evt_tx, start_time));
        if auto_scan {
            let _ = cmd_tx.send(UsbCommand::Rescan);
        }
        Self { tx: cmd_tx }
    }

    pub fn rescan(&self) {
        let _ = self.tx.send(UsbCommand::Rescan);
    }

    pub fn connect(&self, id: String) {
        let _ = self.tx.send(UsbCommand::ConnectId(id));
    }

    pub fn disconnect(&self) {
        let _ = self.tx.send(UsbCommand::Disconnect);
    }

    pub fn send(&self, channel: u8, cmd_index: u8, payload: Vec<u8>, note: String) {
        let _ = self.tx.send(UsbCommand::SendRaw {
            channel,
            cmd_index,
            payload,
            note,
        });
    }
}

impl Drop for UsbWorkerHandle {
    fn drop(&mut self) {
        let _ = self.tx.send(UsbCommand::Shutdown);
    }
}

fn usb_worker_loop(
    cmd_rx: Receiver<UsbCommand>,
    evt_tx: Sender<TransportEvent>,
    start_time: Instant,
) {
    let mut active_device: Option<(hidapi::HidDevice, DiscoveredDevice)> = None;
    let mut encryption = EncryptionMode::None;
    let mut last_scan: Vec<DiscoveredDevice> = Vec::new();
    let mut pending_followup_queries: Vec<(u8, &'static str)> = Vec::new();
    let mut last_query_sent = Instant::now();

    loop {
        let timeout = if active_device.is_some() {
            Duration::from_millis(20)
        } else {
            Duration::from_millis(120)
        };

        match cmd_rx.recv_timeout(timeout) {
            Ok(UsbCommand::Shutdown) => break,
            Ok(UsbCommand::Rescan) => match enumerate_edifier_hid() {
                Ok(devices) => {
                    last_scan = devices.clone();
                    let _ = evt_tx.send(TransportEvent::ScanComplete {
                        transport: TransportKind::Usb,
                        devices: devices.clone(),
                        error: None,
                    });
                    if active_device.is_none() {
                        if let Some(first) = devices.first() {
                            if let Ok((dev, followups)) =
                                open_and_handshake_usb(first, &mut encryption, &evt_tx, start_time)
                            {
                                active_device = Some((dev, first.clone()));
                                pending_followup_queries = followups;
                                last_query_sent = Instant::now();
                            }
                        }
                    }
                }
                Err(err) => {
                    let _ = evt_tx.send(TransportEvent::ScanComplete {
                        transport: TransportKind::Usb,
                        devices: Vec::new(),
                        error: Some(err),
                    });
                }
            },
            Ok(UsbCommand::ConnectId(id)) => {
                active_device = None;
                pending_followup_queries.clear();
                if let Some(target) = last_scan.iter().find(|d| d.id == id).cloned() {
                    if let Ok((dev, followups)) =
                        open_and_handshake_usb(&target, &mut encryption, &evt_tx, start_time)
                    {
                        active_device = Some((dev, target));
                        pending_followup_queries = followups;
                        last_query_sent = Instant::now();
                    }
                }
            }
            Ok(UsbCommand::Disconnect) => {
                pending_followup_queries.clear();
                if active_device.take().is_some() {
                    let _ = evt_tx.send(TransportEvent::Disconnected {
                        transport: TransportKind::Usb,
                        reason: "USB device disconnected".to_string(),
                    });
                }
            }
            Ok(UsbCommand::SendRaw {
                channel,
                cmd_index,
                payload,
                note,
            }) => {
                if let Some((ref dev, _)) = active_device {
                    let frame = build_hid_frame(channel, cmd_index, &payload, encryption);
                    let visible = (7 + payload.len()).min(HID_REPORT_LEN);
                    match dev.write(&frame) {
                        Ok(_) => {
                            let _ = evt_tx.send(TransportEvent::PacketLog(PacketLogEntry {
                                timestamp_s: start_time.elapsed().as_secs_f64(),
                                transport: TransportKind::Usb,
                                direction: "TX",
                                cmd_index,
                                cmd_label: command_name(cmd_index),
                                raw_hex: format_hex(&frame[..visible]),
                                note,
                            }));
                        }
                        Err(e) => {
                            active_device = None;
                            pending_followup_queries.clear();
                            let _ = evt_tx.send(TransportEvent::Disconnected {
                                transport: TransportKind::Usb,
                                reason: format!("USB write error: {e}"),
                            });
                        }
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        // Drain paced follow-up queries (40ms apart so firmware never drops packets)
        if !pending_followup_queries.is_empty()
            && last_query_sent.elapsed() >= Duration::from_millis(40)
        {
            if let Some((ref dev, _)) = active_device {
                let (c, note) = pending_followup_queries.remove(0);
                let frame = build_hid_frame(CHANNEL_PRIMARY, c, &[], encryption);
                if dev.write(&frame).is_ok() {
                    let _ = evt_tx.send(TransportEvent::PacketLog(PacketLogEntry {
                        timestamp_s: start_time.elapsed().as_secs_f64(),
                        transport: TransportKind::Usb,
                        direction: "TX",
                        cmd_index: c,
                        cmd_label: command_name(c),
                        raw_hex: format_hex(&frame[..7]),
                        note: note.to_string(),
                    }));
                }
                last_query_sent = Instant::now();
            }
        }

        // Poll inbound USB HID packets
        if let Some((ref dev, _)) = active_device {
            let mut buf = [0u8; HID_REPORT_LEN];
            match dev.read_timeout(&mut buf, 10) {
                Ok(n) if n >= 7 => {
                    if let Some(parsed) = parse_hid_frame(&buf[..n], encryption) {
                        let visible = (7 + parsed.payload.len()).min(n);
                        let _ = evt_tx.send(TransportEvent::PacketLog(PacketLogEntry {
                            timestamp_s: start_time.elapsed().as_secs_f64(),
                            transport: TransportKind::Usb,
                            direction: "RX",
                            cmd_index: parsed.cmd_index,
                            cmd_label: command_name(parsed.cmd_index),
                            raw_hex: format_hex(&buf[..visible]),
                            note: if parsed.crc_valid {
                                "CRC OK".to_string()
                            } else {
                                "CRC mismatch".to_string()
                            },
                        }));
                        dispatch_inbound_frame(
                            &parsed,
                            &mut encryption,
                            &evt_tx,
                            &mut pending_followup_queries,
                        );
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    active_device = None;
                    pending_followup_queries.clear();
                    let _ = evt_tx.send(TransportEvent::Disconnected {
                        transport: TransportKind::Usb,
                        reason: format!("USB read error: {e}"),
                    });
                }
            }
        }
    }
}

fn open_and_handshake_usb(
    info: &DiscoveredDevice,
    encryption: &mut EncryptionMode,
    evt_tx: &Sender<TransportEvent>,
    start_time: Instant,
) -> Result<(hidapi::HidDevice, Vec<(u8, &'static str)>), String> {
    let api = hidapi::HidApi::new().map_err(|e| format!("{e}"))?;
    let cpath = std::ffi::CString::new(info.id.as_str()).map_err(|e| format!("{e}"))?;
    let dev = api.open_path(&cpath).map_err(|e| format!("{e}"))?;
    *encryption = EncryptionMode::None;

    // Step 1: Send CM_65 and wait briefly for encryption negotiation BEFORE sending CM_D8
    let base_tx = build_hid_frame(CHANNEL_PRIMARY, cmd::BASE_INFO_QUERY, &[], *encryption);
    if dev.write(&base_tx).is_ok() {
        let _ = evt_tx.send(TransportEvent::PacketLog(PacketLogEntry {
            timestamp_s: start_time.elapsed().as_secs_f64(),
            transport: TransportKind::Usb,
            direction: "TX",
            cmd_index: cmd::BASE_INFO_QUERY,
            cmd_label: command_name(cmd::BASE_INFO_QUERY),
            raw_hex: format_hex(&base_tx[..7]),
            note: "Base info handshake".to_string(),
        }));
    }

    let deadline = Instant::now() + Duration::from_millis(250);
    let mut buf = [0u8; HID_REPORT_LEN];
    while Instant::now() < deadline {
        if let Ok(n) = dev.read_timeout(&mut buf, 30) {
            if n >= 7 {
                if let Some(parsed) = parse_hid_frame(&buf[..n], *encryption) {
                    if parsed.cmd_index == cmd::BASE_INFO_QUERY && parsed.payload.len() >= 4 {
                        *encryption = EncryptionMode::from_byte(parsed.payload[1]);
                        let _ = evt_tx.send(TransportEvent::PacketLog(PacketLogEntry {
                            timestamp_s: start_time.elapsed().as_secs_f64(),
                            transport: TransportKind::Usb,
                            direction: "RX",
                            cmd_index: parsed.cmd_index,
                            cmd_label: command_name(parsed.cmd_index),
                            raw_hex: format_hex(&buf[..(7 + parsed.payload.len()).min(n)]),
                            note: format!("Enc: {}", encryption.label()),
                        }));
                        break;
                    }
                }
            }
        }
    }

    let _ = evt_tx.send(TransportEvent::Connected {
        device: info.clone(),
        encryption: *encryption,
    });

    // Step 2: Queue CM_D8 first, followed by basic identity queries
    let followups = vec![
        (cmd::DEVICE_CAPS_QUERY, "Query D8 capabilities"),
        (cmd::VERSION_QUERY, "Query firmware version"),
        (cmd::MAC_QUERY, "Query Bluetooth MAC"),
        (cmd::NAME_QUERY, "Query device name"),
    ];
    Ok((dev, followups))
}

/// Shared inbound telemetry decoder used by BOTH USB HID and Bluetooth LE transports.
pub fn dispatch_inbound_frame(
    frame: &ParsedFrame,
    encryption: &mut EncryptionMode,
    evt_tx: &Sender<TransportEvent>,
    followup_queue: &mut Vec<(u8, &'static str)>,
) {
    let p = &frame.payload;
    match frame.cmd_index {
        cmd::BASE_INFO_QUERY if p.len() >= 4 => {
            *encryption = EncryptionMode::from_byte(p[1]);
            let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::Encryption(
                *encryption,
            )));
        }
        cmd::DEVICE_CAPS_QUERY if !p.is_empty() => {
            let caps = D8Capabilities::parse(p);
            // Only query states for features this device actually supports!
            if caps.show_battery {
                followup_queue.push((cmd::BATTERY_QUERY, "Query battery"));
            }
            if caps.volume_settings {
                followup_queue.push((cmd::VOLUME_QUERY, "Query volume"));
            }
            if caps.has_anc {
                followup_queue.push((cmd::ANC_QUERY, "Query ANC state"));
            }
            if caps.sound_scene_mode {
                followup_queue.push((cmd::SOUND_MODE_QUERY, "Query sound scene"));
            }
            if caps.supports_eq() {
                followup_queue.push((cmd::EQ_PRESET_QUERY, "Query EQ preset"));
            }
            if caps.supports_lighting() {
                followup_queue.push((cmd::AMBIENT_LIGHT_QUERY, "Query ambient lighting"));
            }
            if caps.auto_shutdown_timer {
                followup_queue.push((cmd::AUTO_SHUTDOWN_QUERY, "Query auto-shutdown"));
            }
            if caps.idle_auto_shutdown {
                followup_queue.push((cmd::IDLE_POWER_OFF_QUERY, "Query idle power-off"));
            }
            if caps.beep_volume {
                followup_queue.push((cmd::PROMPT_LEVEL_QUERY, "Query prompt level"));
            }
            if caps.bass_adjust {
                followup_queue.push((cmd::BASS_QUERY, "Query bass boost"));
            }
            let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::Capabilities(caps)));
        }
        cmd::VERSION_QUERY if !p.is_empty() => {
            let ver = p
                .iter()
                .map(|b| b.to_string())
                .collect::<Vec<_>>()
                .join(".");
            let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::FirmwareVersion(
                ver,
            )));
        }
        cmd::MAC_QUERY if p.len() >= 6 => {
            let mac = p[..6]
                .iter()
                .map(|b| format!("{:02X}", b))
                .collect::<Vec<_>>()
                .join(":");
            let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::MacAddress(mac)));
        }
        cmd::NAME_QUERY if !p.is_empty() => {
            let name = String::from_utf8_lossy(p)
                .trim_end_matches('\0')
                .trim()
                .to_string();
            if !name.is_empty() {
                let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::DeviceName(name)));
            }
        }
        cmd::VOLUME_QUERY if p.len() >= 2 => {
            let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::Volume {
                max: p[0],
                current: p[1],
            }));
        }
        cmd::BATTERY_QUERY if !p.is_empty() => {
            let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::Battery(
                p[0].min(100),
            )));
        }
        cmd::ANC_QUERY | cmd::ANC_SET if p.len() >= 2 => {
            let db = p.get(2).map(|&b| b as i8);
            let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::Anc {
                anc_index: p[0],
                rr: p[1],
                ambient_db: db,
            }));
        }
        cmd::EQ_PRESET_QUERY if !p.is_empty() => {
            let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::EqPreset(p[0])));
        }
        cmd::SOUND_MODE_QUERY if p.len() >= 2 => {
            let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::SoundMode {
                rr: p[0],
                scene_index: p[1],
            }));
        }
        cmd::AUTO_SHUTDOWN_QUERY if p.len() >= 2 => {
            let mins = ((p[0] as u16) << 8) | (p[1] as u16);
            let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::AutoShutdown(mins)));
        }
        cmd::PROMPT_LEVEL_QUERY | cmd::PROMPT_LEVEL_SET if !p.is_empty() => {
            let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::PromptLevel(p[0])));
        }
        cmd::BASS_QUERY | cmd::BASS_SET if !p.is_empty() => {
            let val = if p.len() >= 2 { p[1] as i8 } else { p[0] as i8 };
            let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::Bass(
                val.clamp(-6, 6),
            )));
        }
        cmd::IDLE_POWER_OFF_QUERY | cmd::IDLE_POWER_OFF_SET if !p.is_empty() => {
            let on = *p.last().unwrap_or(&0) != 0;
            let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::IdlePowerOff(on)));
        }
        cmd::AMBIENT_LIGHT_QUERY if p.len() >= 6 => {
            let _ = evt_tx.send(TransportEvent::Telemetry(DeviceTelemetry::AmbientLight {
                mode: p[0],
                r: p[1],
                g: p[2],
                b: p[3],
                brightness: p[4].min(100),
                speed: p[5].min(10),
            }));
        }
        _ => {}
    }
}
