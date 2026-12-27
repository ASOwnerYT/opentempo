//! Cross-platform Bluetooth Low Energy (BLE) transport for Edifier ConneX devices
//! using `btleplug` (CoreBluetooth on macOS, WinRT on Windows, BlueZ on Linux).
//!
//! Runs CoreBluetooth/BLE inside an isolated child worker (`opentempo --ble-worker`)
//! so that OS privacy aborts (such as macOS TCC SIGABRT when launched from a parent
//! process lacking `NSBluetoothAlwaysUsageDescription`) are surfaced as a clean
//! error message instead of crashing the desktop GUI.

use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use btleplug::api::{
    Central, CentralState, CharPropFlags, Characteristic, Manager as _, Peripheral as _,
    ScanFilter, WriteType,
};
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures::StreamExt;
use tokio::sync::mpsc as tokio_mpsc;
use uuid::Uuid;

use crate::protocol::{
    build_ble_frame, cmd, command_name, format_hex, infer_device_kind, parse_ble_frame,
    CHANNEL_PRIMARY, EDIFIER_VID, EncryptionMode, ParsedFrame,
};
use crate::usb::{
    dispatch_inbound_frame, DiscoveredDevice, PacketLogEntry, TransportEvent, TransportKind,
};

const EDIFIER_BLE_SUFFIX: &str = "1a48-11e9-ab14-d663bd873d93";

pub enum BleCommand {
    Scan,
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

/// GUI-side handle that supervises the isolated `--ble-worker` child process.
pub struct BleWorkerHandle {
    tx: Sender<BleCommand>,
}

impl BleWorkerHandle {
    pub fn spawn(evt_tx: Sender<TransportEvent>, start_time: Instant) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        thread::spawn(move || supervisor_loop(cmd_rx, evt_tx, start_time));
        Self { tx: cmd_tx }
    }

    pub fn scan(&self) {
        let _ = self.tx.send(BleCommand::Scan);
    }

    pub fn connect(&self, id: String) {
        let _ = self.tx.send(BleCommand::ConnectId(id));
    }

    pub fn disconnect(&self) {
        let _ = self.tx.send(BleCommand::Disconnect);
    }

    pub fn send(&self, channel: u8, cmd_index: u8, payload: Vec<u8>, note: String) {
        let _ = self.tx.send(BleCommand::SendRaw {
            channel,
            cmd_index,
            payload,
            note,
        });
    }
}

impl Drop for BleWorkerHandle {
    fn drop(&mut self) {
        let _ = self.tx.send(BleCommand::Shutdown);
    }
}

struct ChildWorker {
    child: Child,
    stdin: std::process::ChildStdin,
    line_rx: Receiver<Option<String>>,
}

fn spawn_child_worker() -> Result<ChildWorker, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Cannot locate executable: {e}"))?;
    let mut child = Command::new(exe)
        .arg("--ble-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to launch Bluetooth worker: {e}"))?;

    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Failed to open Bluetooth worker stdin".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed to open Bluetooth worker stdout".to_string())?;

    let (line_tx, line_rx) = mpsc::channel();
    thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            match line {
                Ok(l) => {
                    if line_tx.send(Some(l)).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = line_tx.send(None);
    });

    Ok(ChildWorker {
        child,
        stdin,
        line_rx,
    })
}

fn describe_worker_crash(status: std::process::ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if status.signal() == Some(6) || status.code() == Some(134) {
            return "macOS denied Bluetooth access for this launcher. Run OpenTempo directly or from Terminal and allow Bluetooth in System Settings > Privacy & Security > Bluetooth.".to_string();
        }
    }
    format!("Bluetooth service exited unexpectedly ({status})")
}

fn supervisor_loop(
    cmd_rx: Receiver<BleCommand>,
    evt_tx: Sender<TransportEvent>,
    start_time: Instant,
) {
    let mut worker: Option<ChildWorker> = None;
    let mut pending_scan_devs: Vec<DiscoveredDevice> = Vec::new();
    let mut encryption = EncryptionMode::None;
    let mut is_scanning = false;
    let mut is_connected = false;

    loop {
        // 1. Drain commands from GUI
        match cmd_rx.recv_timeout(Duration::from_millis(25)) {
            Ok(BleCommand::Shutdown) => {
                if let Some(mut w) = worker.take() {
                    let _ = writeln!(w.stdin, "QUIT");
                    let _ = w.stdin.flush();
                    let _ = w.child.kill();
                    let _ = w.child.wait();
                }
                break;
            }
            Ok(BleCommand::Scan) => {
                if worker.is_none() {
                    match spawn_child_worker() {
                        Ok(w) => worker = Some(w),
                        Err(err) => {
                            let _ = evt_tx.send(TransportEvent::ScanComplete {
                                transport: TransportKind::Bluetooth,
                                devices: Vec::new(),
                                error: Some(err),
                            });
                            continue;
                        }
                    }
                }
                pending_scan_devs.clear();
                is_scanning = true;
                if let Some(ref mut w) = worker {
                    if writeln!(w.stdin, "SCAN").is_err() || w.stdin.flush().is_err() {
                        worker = None;
                        is_scanning = false;
                        let _ = evt_tx.send(TransportEvent::ScanComplete {
                            transport: TransportKind::Bluetooth,
                            devices: Vec::new(),
                            error: Some("Bluetooth worker pipe closed".to_string()),
                        });
                    }
                }
            }
            Ok(BleCommand::ConnectId(id)) => {
                if let Some(ref mut w) = worker {
                    let _ = writeln!(w.stdin, "CONNECT {id}");
                    let _ = w.stdin.flush();
                } else {
                    let _ = evt_tx.send(TransportEvent::Disconnected {
                        transport: TransportKind::Bluetooth,
                        reason: "Scan Bluetooth before connecting".to_string(),
                    });
                }
            }
            Ok(BleCommand::Disconnect) => {
                is_connected = false;
                if let Some(ref mut w) = worker {
                    let _ = writeln!(w.stdin, "DISCONNECT");
                    let _ = w.stdin.flush();
                }
            }
            Ok(BleCommand::SendRaw {
                channel,
                cmd_index,
                payload,
                note,
            }) => {
                if let Some(ref mut w) = worker {
                    let hex_p = encode_hex_compact(&payload);
                    let safe_note = note.replace(['\r', '\n'], " ");
                    let _ = writeln!(
                        w.stdin,
                        "SEND {:02X} {:02X} {}|{}",
                        channel, cmd_index, hex_p, safe_note
                    );
                    let _ = w.stdin.flush();
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                if let Some(mut w) = worker.take() {
                    let _ = w.child.kill();
                    let _ = w.child.wait();
                }
                break;
            }
        }

        // 2. Drain lines from worker stdout
        let mut worker_died = false;
        let mut followups_to_send: Vec<(u8, &'static str)> = Vec::new();
        if let Some(ref w) = worker {
            while let Ok(msg) = w.line_rx.try_recv() {
                match msg {
                    None => {
                        worker_died = true;
                        break;
                    }
                    Some(line) => {
                        handle_worker_line(
                            &line,
                            &mut pending_scan_devs,
                            &mut is_scanning,
                            &mut is_connected,
                            &mut encryption,
                            &evt_tx,
                            &mut followups_to_send,
                            start_time,
                        );
                    }
                }
            }
        }

        if let Some(ref mut w) = worker {
            for (c, note) in followups_to_send {
                let _ = writeln!(w.stdin, "SEND {:02X} {:02X} |{}", CHANNEL_PRIMARY, c, note);
            }
            let _ = w.stdin.flush();
        }

        if worker_died {
            if let Some(mut w) = worker.take() {
                let msg = match w.child.wait() {
                    Ok(status) => describe_worker_crash(status),
                    Err(e) => format!("Bluetooth worker terminated: {e}"),
                };
                if is_scanning {
                    is_scanning = false;
                    let _ = evt_tx.send(TransportEvent::ScanComplete {
                        transport: TransportKind::Bluetooth,
                        devices: Vec::new(),
                        error: Some(msg.clone()),
                    });
                }
                if is_connected {
                    is_connected = false;
                    let _ = evt_tx.send(TransportEvent::Disconnected {
                        transport: TransportKind::Bluetooth,
                        reason: msg,
                    });
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_worker_line(
    line: &str,
    pending_scan_devs: &mut Vec<DiscoveredDevice>,
    is_scanning: &mut bool,
    is_connected: &mut bool,
    encryption: &mut EncryptionMode,
    evt_tx: &Sender<TransportEvent>,
    followups: &mut Vec<(u8, &'static str)>,
    start_time: Instant,
) {
    if let Some(rest) = line.strip_prefix("DEV ") {
        if let Some((id, name)) = rest.split_once('\t') {
            pending_scan_devs.push(DiscoveredDevice {
                id: id.to_string(),
                transport: TransportKind::Bluetooth,
                name: name.to_string(),
                vid: EDIFIER_VID,
                pid: 0,
                usage_page: 0,
                kind: infer_device_kind(name, 0),
            });
        }
    } else if line == "SCAN_END" {
        *is_scanning = false;
        let devs = std::mem::take(pending_scan_devs);
        let _ = evt_tx.send(TransportEvent::ScanComplete {
            transport: TransportKind::Bluetooth,
            devices: devs,
            error: None,
        });
    } else if let Some(err) = line.strip_prefix("SCAN_ERR ") {
        *is_scanning = false;
        pending_scan_devs.clear();
        let _ = evt_tx.send(TransportEvent::ScanComplete {
            transport: TransportKind::Bluetooth,
            devices: Vec::new(),
            error: Some(err.to_string()),
        });
    } else if let Some(rest) = line.strip_prefix("CONNECTED ") {
        let parts: Vec<&str> = rest.split('\t').collect();
        if parts.len() >= 3 {
            let id = parts[0].to_string();
            let name = parts[1].to_string();
            let enc_b = u8::from_str_radix(parts[2], 16).unwrap_or(0);
            *encryption = EncryptionMode::from_byte(enc_b);
            *is_connected = true;
            let dev = DiscoveredDevice {
                id,
                transport: TransportKind::Bluetooth,
                name: name.clone(),
                vid: EDIFIER_VID,
                pid: 0,
                usage_page: 0,
                kind: infer_device_kind(&name, 0),
            };
            let _ = evt_tx.send(TransportEvent::Connected {
                device: dev,
                encryption: *encryption,
            });
        }
    } else if let Some(reason) = line.strip_prefix("DISCONNECTED ") {
        *is_connected = false;
        let _ = evt_tx.send(TransportEvent::Disconnected {
            transport: TransportKind::Bluetooth,
            reason: reason.to_string(),
        });
    } else if let Some(rest) = line.strip_prefix("PKT ") {
        let parts: Vec<&str> = rest.split('\t').collect();
        if parts.len() >= 4 {
            let dir: &'static str = if parts[0] == "TX" { "TX" } else { "RX" };
            let cmd_idx = u8::from_str_radix(parts[1], 16).unwrap_or(0);
            let raw_hex = parts[2].to_string();
            let note = parts[3].to_string();
            let _ = evt_tx.send(TransportEvent::PacketLog(PacketLogEntry {
                timestamp_s: start_time.elapsed().as_secs_f64(),
                transport: TransportKind::Bluetooth,
                direction: dir,
                cmd_index: cmd_idx,
                cmd_label: command_name(cmd_idx),
                raw_hex,
                note,
            }));
        }
    } else if let Some(rest) = line.strip_prefix("RX_FRAME ") {
        let parts: Vec<&str> = rest.split('\t').collect();
        if parts.len() >= 3 {
            let cmd_idx = u8::from_str_radix(parts[0], 16).unwrap_or(0);
            let crc_ok = parts[1] == "1";
            let payload = decode_hex_compact(parts[2]);
            let parsed = ParsedFrame {
                header: 0xBB,
                channel: CHANNEL_PRIMARY,
                cmd_index: cmd_idx,
                payload,
                crc_valid: crc_ok,
            };
            dispatch_inbound_frame(&parsed, encryption, evt_tx, followups);
        }
    }
}

fn encode_hex_compact(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02X}", b)).collect()
}

fn decode_hex_compact(s: &str) -> Vec<u8> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i + 1 < bytes.len() {
        if let Ok(hex_str) = std::str::from_utf8(&bytes[i..i + 2]) {
            if let Ok(v) = u8::from_str_radix(hex_str, 16) {
                out.push(v);
            }
        }
        i += 2;
    }
    out
}

// ============================================================================
// Isolated Child Worker Process (`opentempo --ble-worker`)
// ============================================================================

fn emit(line: &str) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

pub fn probe_first_ble_device() -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| format!("{e}"))?;
    rt.block_on(async {
        let (_mgr, adapter) = init_adapter().await?;
        let found = scan_with_adapter(&adapter).await?;
        let Some((dev, periph)) = found.into_iter().next() else {
            println!("No Edifier BLE devices found.");
            return Ok(());
        };
        println!("Found BLE device: {} ({})", dev.name, dev.id);
        periph.connect().await.map_err(|e| format!("connect: {e}"))?;
        periph
            .discover_services()
            .await
            .map_err(|e| format!("discover: {e}"))?;
        for ch in periph.characteristics() {
            println!(
                "  char svc={} uuid={} props={:?}",
                ch.service_uuid, ch.uuid, ch.properties
            );
        }
        let (mut conn, mut rx) = connect_edifier_ble(&dev, periph).await?;
        // Wait 400ms after CM_65 and print all incoming raw frames
        tokio::time::sleep(Duration::from_millis(400)).await;
        while let Ok(bytes) = rx.try_recv() {
            println!("  [after CM_65] RAW RX: {}", format_hex(&bytes));
            if let Some(p) = parse_ble_frame(&bytes, conn.encryption) {
                println!(
                    "    parsed cmd=0x{:02X} crc={} payload={}",
                    p.cmd_index,
                    p.crc_valid,
                    format_hex(&p.payload)
                );
                if p.cmd_index == cmd::BASE_INFO_QUERY && p.payload.len() >= 2 {
                    conn.encryption = EncryptionMode::from_byte(p.payload[1]);
                    println!("    -> negotiated enc: {}", conn.encryption.label());
                }
            }
        }
        // Now retry CM_65 after delay and also send CM_C6 (version) and CM_D8
        for (c, label) in [
            (cmd::DEVICE_CAPS_QUERY, "CM_D8"),
            (cmd::VERSION_QUERY, "CM_C6"),
            (cmd::NAME_QUERY, "CM_C9"),
            (cmd::BATTERY_QUERY, "CM_D0"),
            (cmd::ANC_QUERY, "CM_CC"),
            (cmd::SOUND_MODE_QUERY, "CM_08"),
            (cmd::EQ_PRESET_QUERY, "CM_D5"),
        ] {
            let f = build_ble_frame(CHANNEL_PRIMARY, c, &[], conn.encryption);
            let _ = conn.peripheral.write(&conn.write_char, &f, conn.write_type).await;
            tokio::time::sleep(Duration::from_millis(250)).await;
            while let Ok(bytes) = rx.try_recv() {
                if let Some(p) = parse_ble_frame(&bytes, conn.encryption) {
                    if p.cmd_index == cmd::BASE_INFO_QUERY && p.payload.len() >= 2 {
                        conn.encryption = EncryptionMode::from_byte(p.payload[1]);
                    }
                    println!(
                        "  RX 0x{:02X} ({:18}) crc={} payload={}",
                        p.cmd_index,
                        label,
                        p.crc_valid,
                        format_hex(&p.payload)
                    );
                    if p.cmd_index == cmd::NAME_QUERY {
                        println!("    -> Name: {:?}", String::from_utf8_lossy(&p.payload));
                    } else if p.cmd_index == cmd::DEVICE_CAPS_QUERY {
                        let caps = crate::protocol::D8Capabilities::parse(&p.payload);
                        println!(
                            "    -> D8: anc={} scene={} eq=0x{:02X} lighting={} input={} batt={} auto_off={} rename={}",
                            caps.has_anc,
                            caps.sound_scene_mode,
                            caps.eq_table_index,
                            caps.supports_lighting(),
                            caps.input_source,
                            caps.show_battery,
                            caps.auto_shutdown_timer,
                            caps.supports_rename()
                        );
                    }
                }
            }
        }
        let _ = conn.peripheral.disconnect().await;
        Ok(())
    })
}

pub fn run_ble_worker_process() {
    let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    else {
        emit("SCAN_ERR Failed to initialize Bluetooth async runtime");
        return;
    };

    let (cmd_tx, cmd_rx) = tokio_mpsc::unbounded_channel::<String>();
    thread::spawn(move || {
        let stdin = io::stdin();
        for line in stdin.lock().lines().map_while(Result::ok) {
            let is_quit = line.trim() == "QUIT";
            let _ = cmd_tx.send(line);
            if is_quit {
                break;
            }
        }
    });

    rt.block_on(worker_async_main(cmd_rx));
}

struct ActiveBleConn {
    peripheral: Peripheral,
    write_char: Characteristic,
    write_type: WriteType,
    encryption: EncryptionMode,
}

async fn worker_async_main(mut cmd_rx: tokio_mpsc::UnboundedReceiver<String>) {
    let mut ble_stack: Option<(Manager, Adapter)> = None;
    let mut cached: Vec<(DiscoveredDevice, Peripheral)> = Vec::new();
    let mut active: Option<ActiveBleConn> = None;
    let mut notif_rx: Option<tokio_mpsc::UnboundedReceiver<Vec<u8>>> = None;
    let mut pending_initial_queries: Vec<(u8, &'static str)> = Vec::new();
    let mut outbound_queue: Vec<(u8, u8, Vec<u8>, String)> = Vec::new();
    let mut handshake_ready_at: Option<Instant> = None;
    let mut last_write_sent = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(35));

    loop {
        tokio::select! {
            line_opt = cmd_rx.recv() => {
                let Some(line) = line_opt else { break; };
                let trimmed = line.trim();
                if trimmed == "QUIT" {
                    if let Some(conn) = active.take() {
                        let _ = conn.peripheral.disconnect().await;
                    }
                    break;
                } else if trimmed == "SCAN" {
                    if ble_stack.is_none() {
                        match init_adapter().await {
                            Ok(pair) => ble_stack = Some(pair),
                            Err(err) => {
                                emit(&format!("SCAN_ERR {err}"));
                                continue;
                            }
                        }
                    }
                    let Some((_, ref adapter)) = ble_stack else { continue; };
                    match scan_with_adapter(adapter).await {
                        Ok(found) => {
                            for (d, _) in &found {
                                emit(&format!("DEV {}\t{}", d.id, d.name));
                            }
                            cached = found;
                            emit("SCAN_END");
                        }
                        Err(err) => emit(&format!("SCAN_ERR {err}")),
                    }
                } else if let Some(id) = trimmed.strip_prefix("CONNECT ") {
                    if let Some(prev) = active.take() {
                        let _ = prev.peripheral.disconnect().await;
                    }
                    notif_rx = None;
                    pending_initial_queries.clear();
                    outbound_queue.clear();
                    handshake_ready_at = None;

                    if let Some((dev, periph)) = cached.iter().find(|(d, _)| d.id == id).cloned() {
                        match connect_edifier_ble(&dev, periph).await {
                            Ok((conn, rx)) => {
                                // Default BLE encryption for Edifier ConneX devices is XOR 0xA5 (0x10);
                                // if the device answers CM_65, conn.encryption updates automatically.
                                emit(&format!("CONNECTED {}\t{}\t10", dev.id, dev.name));
                                active = Some(conn);
                                notif_rx = Some(rx);
                                handshake_ready_at = Some(Instant::now() + Duration::from_millis(300));
                                pending_initial_queries = vec![
                                    (cmd::DEVICE_CAPS_QUERY, "Query D8 capabilities"),
                                    (cmd::VERSION_QUERY, "Query firmware version"),
                                    (cmd::MAC_QUERY, "Query Bluetooth MAC"),
                                    (cmd::NAME_QUERY, "Query device name"),
                                ];
                            }
                            Err(err) => emit(&format!("DISCONNECTED Bluetooth connect failed: {err}")),
                        }
                    } else {
                        emit("DISCONNECTED Device not found in Bluetooth scan cache");
                    }
                } else if trimmed == "DISCONNECT" {
                    notif_rx = None;
                    pending_initial_queries.clear();
                    outbound_queue.clear();
                    if let Some(conn) = active.take() {
                        let _ = conn.peripheral.disconnect().await;
                        emit("DISCONNECTED Bluetooth disconnected");
                    }
                } else if let Some(rest) = trimmed.strip_prefix("SEND ") {
                    if let Some((head, note)) = rest.split_once('|') {
                        let parts: Vec<&str> = head.split_whitespace().collect();
                        if parts.len() >= 2 {
                            let ch = u8::from_str_radix(parts[0], 16).unwrap_or(CHANNEL_PRIMARY);
                            let c = u8::from_str_radix(parts[1], 16).unwrap_or(0);
                            let payload = parts.get(2).map(|s| decode_hex_compact(s)).unwrap_or_default();
                            outbound_queue.push((ch, c, payload, note.to_string()));
                        }
                    }
                }
            }
            _ = tick.tick() => {
                if let Some(ref mut rx) = notif_rx {
                    while let Ok(bytes) = rx.try_recv() {
                        if let Some(ref mut conn) = active {
                            if let Some(parsed) = parse_ble_frame(&bytes, conn.encryption) {
                                if parsed.cmd_index == cmd::BASE_INFO_QUERY && parsed.payload.len() >= 2 {
                                    conn.encryption = EncryptionMode::from_byte(parsed.payload[1]);
                                    handshake_ready_at = Some(Instant::now());
                                }
                                emit(&format!(
                                    "PKT RX\t{:02X}\t{}\t{}",
                                    parsed.cmd_index,
                                    format_hex(&bytes),
                                    if parsed.crc_valid { "CRC OK" } else { "CRC mismatch" }
                                ));
                                emit(&format!(
                                    "RX_FRAME {:02X}\t{}\t{}",
                                    parsed.cmd_index,
                                    u8::from(parsed.crc_valid),
                                    encode_hex_compact(&parsed.payload)
                                ));
                            }
                        }
                    }
                }

                let handshake_done = handshake_ready_at
                    .map(|t| Instant::now() >= t)
                    .unwrap_or(false);
                if handshake_done && last_write_sent.elapsed() >= Duration::from_millis(65) {
                    if let Some(ref conn) = active {
                        let next_msg = if !outbound_queue.is_empty() {
                            Some(outbound_queue.remove(0))
                        } else if !pending_initial_queries.is_empty() {
                            let (c, note) = pending_initial_queries.remove(0);
                            Some((CHANNEL_PRIMARY, c, Vec::new(), note.to_string()))
                        } else {
                            None
                        };
                        if let Some((ch, c, payload, note)) = next_msg {
                            let frame = build_ble_frame(ch, c, &payload, conn.encryption);
                            match conn
                                .peripheral
                                .write(&conn.write_char, &frame, conn.write_type)
                                .await
                            {
                                Ok(_) => {
                                    emit(&format!("PKT TX\t{:02X}\t{}\t{}", c, format_hex(&frame), note));
                                }
                                Err(e) => {
                                    let _ = conn.peripheral.disconnect().await;
                                    active = None;
                                    notif_rx = None;
                                    outbound_queue.clear();
                                    pending_initial_queries.clear();
                                    emit(&format!("DISCONNECTED Bluetooth write error: {e}"));
                                }
                            }
                            last_write_sent = Instant::now();
                        }
                    }
                }
            }
        }
    }
}

fn is_edifier_uuid(u: &Uuid) -> bool {
    let s = u.to_string().to_lowercase();
    s.starts_with("4809") || s.ends_with(EDIFIER_BLE_SUFFIX)
}

fn is_edifier_ble_device(name: Option<&str>, services: &[Uuid]) -> bool {
    if services.iter().any(is_edifier_uuid) {
        return true;
    }
    if let Some(n) = name {
        let lower = n.to_lowercase();
        for kw in [
            "edifier",
            "hecate",
            "stax spirit",
            "neobuds",
            "es850",
            "wh950",
            "wh700",
            "w820",
            "w830",
            "halo space",
            "evo space",
            "halo soundbar",
            "s880",
            "m30",
            "qs30",
            "qr30",
            "m60",
        ] {
            if lower.contains(kw) {
                return true;
            }
        }
    }
    false
}

async fn init_adapter() -> Result<(Manager, Adapter), String> {
    let manager = Manager::new()
        .await
        .map_err(|e| format!("Bluetooth unavailable: {e}"))?;
    let adapters = manager
        .adapters()
        .await
        .map_err(|e| format!("Bluetooth adapter error: {e}"))?;
    let adapter = adapters
        .into_iter()
        .next()
        .ok_or_else(|| "No Bluetooth adapter found".to_string())?;
    Ok((manager, adapter))
}

async fn ensure_adapter_ready(adapter: &Adapter) -> Result<(), String> {
    for _ in 0..15 {
        match adapter.adapter_state().await {
            Ok(CentralState::PoweredOn) => return Ok(()),
            Ok(CentralState::PoweredOff) => {
                return Err(
                    "Bluetooth is turned off. Please enable Bluetooth in system settings."
                        .to_string(),
                );
            }
            _ => tokio::time::sleep(Duration::from_millis(120)).await,
        }
    }
    Ok(())
}

/// CLI `--scan-bluetooth` helper (uses the same crash-isolated worker).
pub fn scan_edifier_ble_cli() -> Result<Vec<DiscoveredDevice>, String> {
    let mut w = spawn_child_worker()?;
    writeln!(w.stdin, "SCAN").map_err(|e| format!("{e}"))?;
    w.stdin.flush().map_err(|e| format!("{e}"))?;

    let mut devs = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let remain = deadline.saturating_duration_since(Instant::now());
        if remain.is_zero() {
            let _ = w.child.kill();
            return Err("Bluetooth scan timed out".to_string());
        }
        match w.line_rx.recv_timeout(remain) {
            Ok(Some(line)) => {
                if let Some(rest) = line.strip_prefix("DEV ") {
                    if let Some((id, name)) = rest.split_once('\t') {
                        devs.push(DiscoveredDevice {
                            id: id.to_string(),
                            transport: TransportKind::Bluetooth,
                            name: name.to_string(),
                            vid: EDIFIER_VID,
                            pid: 0,
                            usage_page: 0,
                            kind: infer_device_kind(name, 0),
                        });
                    }
                } else if line == "SCAN_END" {
                    let _ = writeln!(w.stdin, "QUIT");
                    let _ = w.child.wait();
                    return Ok(devs);
                } else if let Some(err) = line.strip_prefix("SCAN_ERR ") {
                    let _ = writeln!(w.stdin, "QUIT");
                    let _ = w.child.wait();
                    return Err(err.to_string());
                }
            }
            Ok(None) | Err(_) => {
                let status = w.child.wait().map_err(|e| format!("{e}"))?;
                return Err(describe_worker_crash(status));
            }
        }
    }
}

async fn scan_with_adapter(
    adapter: &Adapter,
) -> Result<Vec<(DiscoveredDevice, Peripheral)>, String> {
    ensure_adapter_ready(adapter).await?;
    adapter
        .start_scan(ScanFilter::default())
        .await
        .map_err(|e| format!("BLE scan start failed: {e}"))?;
    tokio::time::sleep(Duration::from_secs(4)).await;
    let _ = adapter.stop_scan().await;

    let peripherals = adapter
        .peripherals()
        .await
        .map_err(|e| format!("BLE peripheral list failed: {e}"))?;

    let mut found = Vec::new();
    for p in peripherals {
        let Ok(Some(props)) = p.properties().await else {
            continue;
        };
        if !is_edifier_ble_device(props.local_name.as_deref(), &props.services) {
            continue;
        }
        let name = props
            .local_name
            .unwrap_or_else(|| format!("Edifier BLE ({})", p.id()));
        let kind = infer_device_kind(&name, 0);
        let dev = DiscoveredDevice {
            id: format!("ble:{}", p.id()),
            transport: TransportKind::Bluetooth,
            name,
            vid: EDIFIER_VID,
            pid: 0,
            usage_page: 0,
            kind,
        };
        found.push((dev, p));
    }
    Ok(found)
}

async fn connect_edifier_ble(
    _info: &DiscoveredDevice,
    peripheral: Peripheral,
) -> Result<(ActiveBleConn, tokio_mpsc::UnboundedReceiver<Vec<u8>>), String> {
    peripheral
        .connect()
        .await
        .map_err(|e| format!("GATT connect: {e}"))?;
    peripheral
        .discover_services()
        .await
        .map_err(|e| format!("GATT discover: {e}"))?;

    let chars = peripheral.characteristics();
    let mut notify_char: Option<Characteristic> = None;
    let mut write_char: Option<Characteristic> = None;

    for ch in &chars {
        let s = ch.uuid.to_string().to_lowercase();
        if s.starts_with("48090001")
            || (is_edifier_uuid(&ch.service_uuid)
                && (ch.properties.contains(CharPropFlags::NOTIFY)
                    || ch.properties.contains(CharPropFlags::INDICATE))
                && notify_char.is_none())
        {
            notify_char = Some(ch.clone());
        }
        if s.starts_with("48090002")
            || (is_edifier_uuid(&ch.service_uuid)
                && (ch.properties.contains(CharPropFlags::WRITE_WITHOUT_RESPONSE)
                    || ch.properties.contains(CharPropFlags::WRITE))
                && write_char.is_none())
        {
            write_char = Some(ch.clone());
        }
    }

    if notify_char.is_none() || write_char.is_none() {
        for ch in &chars {
            if notify_char.is_none()
                && (ch.properties.contains(CharPropFlags::NOTIFY)
                    || ch.properties.contains(CharPropFlags::INDICATE))
            {
                notify_char = Some(ch.clone());
            }
            if write_char.is_none()
                && (ch.properties.contains(CharPropFlags::WRITE_WITHOUT_RESPONSE)
                    || ch.properties.contains(CharPropFlags::WRITE))
            {
                write_char = Some(ch.clone());
            }
        }
    }

    let notify_c = notify_char.ok_or_else(|| "No BLE notify characteristic found".to_string())?;
    let write_c = write_char.ok_or_else(|| "No BLE write characteristic found".to_string())?;
    let write_type = if write_c
        .properties
        .contains(CharPropFlags::WRITE_WITHOUT_RESPONSE)
    {
        WriteType::WithoutResponse
    } else {
        WriteType::WithResponse
    };

    peripheral
        .subscribe(&notify_c)
        .await
        .map_err(|e| format!("BLE subscribe failed: {e}"))?;

    let mut stream = peripheral
        .notifications()
        .await
        .map_err(|e| format!("BLE notification stream failed: {e}"))?;

    let (ntx, nrx) = tokio_mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(item) = stream.next().await {
            if ntx.send(item.value).is_err() {
                break;
            }
        }
    });

    // Edifier ConneX BLE devices encrypt payloads with XOR 0xA5 (0x10) by default
    // and generally do not answer CM_65 over BLE; if a model does answer CM_65,
    // conn.encryption is updated from its reply.
    let encryption = EncryptionMode::XorA5;

    // Send initial CM_65 base info handshake (always plaintext per protocol)
    let base_frame = build_ble_frame(CHANNEL_PRIMARY, cmd::BASE_INFO_QUERY, &[], encryption);
    if peripheral
        .write(&write_c, &base_frame, write_type)
        .await
        .is_ok()
    {
        emit(&format!(
            "PKT TX\t{:02X}\t{}\tBLE base info handshake",
            cmd::BASE_INFO_QUERY,
            format_hex(&base_frame)
        ));
    }

    Ok((
        ActiveBleConn {
            peripheral,
            write_char: write_c,
            write_type,
            encryption,
        },
        nrx,
    ))
}
