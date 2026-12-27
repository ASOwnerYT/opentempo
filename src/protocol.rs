//! Edifier USB HID & Bluetooth Low Energy (ConneX) wire protocol.
//!
//! Framing, command IDs, encryption, `CM_D8` (`D8Bean`) capability flags, and
//! mode tables (`NoiseReduction.json`, `SoundModes.json`, `EQ.json`,
//! `InputSource.json`, `AmbientLight.json`) derived directly from EDIFIER TempoHub.

use serde::{Deserialize, Serialize};

pub const EDIFIER_VID: u16 = 0x2D99; // 11673
pub const HID_USAGE_PAGE_PRIMARY: u16 = 0xFF14; // 65300
pub const HID_USAGE_PAGE_FALLBACK: u16 = 0xFF00; // 65280
pub const HID_REPORT_LEN: usize = 64;

pub const TX_REPORT_ID: u8 = 0x2E; // 46
pub const TX_HEADER: u8 = 0xAA; // 170
pub const RX_REPORT_ID_PRIMARY: u8 = 0x2F; // 47
pub const RX_REPORT_ID_ALT: u8 = 0x55; // 85
pub const RX_HEADER_BB: u8 = 0xBB;
pub const RX_HEADER_CC: u8 = 0xCC;

pub const CHANNEL_PRIMARY: u8 = 0xEC; // 236
#[allow(dead_code)]
pub const CHANNEL_EXTENDED: u8 = 0xED; // 237

pub const XOR_ENCRYPTION_KEY: u8 = 0xA5; // 165
pub const XTEA_DELTA: u32 = 0x9E37_79B9;

/// Known Edifier USB product metadata (VID 0x2D99).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Headset,
    Soundbar,
    Speaker,
    Dongle,
}

#[derive(Debug, Clone)]
pub struct ProductSpec {
    pub name: &'static str,
    pub vid: u16,
    pub pid: u16,
    pub kind: DeviceKind,
}

pub const SUPPORTED_PRODUCTS: &[ProductSpec] = &[
    ProductSpec { name: "Halo Space", vid: EDIFIER_VID, pid: 0xE048, kind: DeviceKind::Headset },
    ProductSpec { name: "Evo Space", vid: EDIFIER_VID, pid: 0xE057, kind: DeviceKind::Headset },
    ProductSpec { name: "ES850NB", vid: EDIFIER_VID, pid: 0xE081, kind: DeviceKind::Headset },
    ProductSpec { name: "Halo Space Dongle", vid: EDIFIER_VID, pid: 0xE049, kind: DeviceKind::Dongle },
    ProductSpec { name: "Halo Soundbar", vid: EDIFIER_VID, pid: 0xA063, kind: DeviceKind::Soundbar },
    ProductSpec { name: "Halo Soundbar Max", vid: EDIFIER_VID, pid: 0xA073, kind: DeviceKind::Soundbar },
    ProductSpec { name: "M30 Plus", vid: EDIFIER_VID, pid: 0xA074, kind: DeviceKind::Soundbar },
    ProductSpec { name: "QS30", vid: EDIFIER_VID, pid: 0xA082, kind: DeviceKind::Soundbar },
    ProductSpec { name: "M30SW", vid: EDIFIER_VID, pid: 0xA061, kind: DeviceKind::Soundbar },
    ProductSpec { name: "Halo 2.0 SE", vid: EDIFIER_VID, pid: 0xA090, kind: DeviceKind::Speaker },
    ProductSpec { name: "QR30", vid: EDIFIER_VID, pid: 0xA101, kind: DeviceKind::Speaker },
];

pub fn lookup_product(vid: u16, pid: u16) -> Option<&'static ProductSpec> {
    SUPPORTED_PRODUCTS
        .iter()
        .find(|p| p.vid == vid && p.pid == pid)
}

pub fn infer_device_kind(name: &str, pid: u16) -> DeviceKind {
    if let Some(p) = lookup_product(EDIFIER_VID, pid) {
        return p.kind;
    }
    let lower = name.to_lowercase();
    if lower.contains("soundbar") || lower.contains("m30") || lower.contains("qs30") {
        DeviceKind::Soundbar
    } else if lower.contains("dongle") {
        DeviceKind::Dongle
    } else if lower.contains("qr")
        || lower.contains("2.0")
        || lower.contains("s880")
        || lower.contains("m60")
        || lower.contains("mr")
        || lower.contains("d32")
    {
        DeviceKind::Speaker
    } else {
        DeviceKind::Headset
    }
}

/// Exact command indices from `driver/edifier_driver.py` (`CommandIndexType`).
#[allow(dead_code)]
pub mod cmd {
    pub const PROMPT_LEVEL_QUERY: u8 = 0x05;
    pub const PROMPT_LEVEL_SET: u8 = 0x06;
    pub const FACTORY_RESET: u8 = 0x07;
    pub const SOUND_MODE_QUERY: u8 = 0x08;
    pub const SOUND_MODE_SET: u8 = 0x09;

    pub const CUSTOM_EQ_QUERY: u8 = 0x43;
    pub const CUSTOM_EQ_SET: u8 = 0x44;
    pub const CUSTOM_EQ_RESET: u8 = 0x45;
    pub const CUSTOM_EQ_SWITCH: u8 = 0x46;
    pub const CUSTOM_EQ_NAME: u8 = 0x47;

    pub const INPUT_SOURCE_SET: u8 = 0x62;
    pub const BASE_INFO_QUERY: u8 = 0x65;
    pub const VOLUME_QUERY: u8 = 0x66;
    pub const VOLUME_SET: u8 = 0x67;
    pub const LIGHT_TIMER_QUERY: u8 = 0x69;
    pub const AMBIENT_LIGHT_QUERY: u8 = 0x6A;
    pub const AMBIENT_LIGHT_SET: u8 = 0x6B;
    pub const LIGHT_TIMER_SET: u8 = 0x70;
    pub const AMBIENT_LIGHT_RESET: u8 = 0x72;
    pub const TIME_SYNC: u8 = 0x77;

    pub const SMART_LIGHT_QUERY: u8 = 0x84;
    pub const SMART_LIGHT_SET: u8 = 0x85;
    pub const PROMPT_TONE_QUERY: u8 = 0x86;
    pub const PROMPT_TONE_SET: u8 = 0x87;
    pub const HEAD_CALIBRATION: u8 = 0x8D;
    pub const HEAD_TRACKING: u8 = 0x8E;

    pub const MIC_STATUS_QUERY: u8 = 0xB3;
    pub const MIC_STATUS_SET: u8 = 0xB4;
    pub const BASS_QUERY: u8 = 0xBE;
    pub const BASS_SET: u8 = 0xBF;

    pub const ANC_SET: u8 = 0xC1;
    pub const EQ_PRESET_SET: u8 = 0xC4;
    pub const VERSION_QUERY: u8 = 0xC6;
    pub const CLEAR_PAIRING: u8 = 0xC7;
    pub const MAC_QUERY: u8 = 0xC8;
    pub const NAME_QUERY: u8 = 0xC9;
    pub const NAME_SET: u8 = 0xCA;
    pub const ANC_QUERY: u8 = 0xCC;
    pub const POWER_OFF: u8 = 0xCE;

    pub const BATTERY_QUERY: u8 = 0xD0;
    pub const AUTO_SHUTDOWN_SET: u8 = 0xD1;
    pub const AUTO_SHUTDOWN_CANCEL: u8 = 0xD2;
    pub const AUTO_SHUTDOWN_QUERY: u8 = 0xD3;
    pub const EQ_PRESET_QUERY: u8 = 0xD5;
    pub const IDLE_POWER_OFF_SET: u8 = 0xD6;
    pub const IDLE_POWER_OFF_QUERY: u8 = 0xD7;
    pub const DEVICE_CAPS_QUERY: u8 = 0xD8;

    pub const CONTROL_QUERY: u8 = 0xF0;
    pub const CONTROL_SET: u8 = 0xF1;
    pub const DEVICE_STATUS_QUERY: u8 = 0xF2;
}

pub fn command_name(index: u8) -> &'static str {
    match index {
        cmd::PROMPT_LEVEL_QUERY => "Prompt Level Query",
        cmd::PROMPT_LEVEL_SET => "Prompt Level Set",
        cmd::FACTORY_RESET => "Factory Reset",
        cmd::SOUND_MODE_QUERY => "Sound Mode Query",
        cmd::SOUND_MODE_SET => "Sound Mode Set",
        cmd::CUSTOM_EQ_QUERY => "Custom EQ Query",
        cmd::CUSTOM_EQ_SET => "Custom EQ Set",
        cmd::CUSTOM_EQ_RESET => "Custom EQ Reset",
        cmd::CUSTOM_EQ_SWITCH => "Custom EQ Switch",
        cmd::CUSTOM_EQ_NAME => "Custom EQ Name",
        cmd::INPUT_SOURCE_SET => "Input Source Set",
        cmd::BASE_INFO_QUERY => "Base Info Query",
        cmd::VOLUME_QUERY => "Volume Query",
        cmd::VOLUME_SET => "Volume Set",
        cmd::LIGHT_TIMER_QUERY => "Light Auto-Off Query",
        cmd::AMBIENT_LIGHT_QUERY => "Ambient Light Query",
        cmd::AMBIENT_LIGHT_SET => "Ambient Light Set",
        cmd::LIGHT_TIMER_SET => "Light Auto-Off Set",
        cmd::AMBIENT_LIGHT_RESET => "Ambient Light Reset",
        cmd::TIME_SYNC => "Time Sync",
        cmd::SMART_LIGHT_QUERY => "Smart Light Query",
        cmd::SMART_LIGHT_SET => "Smart Light Set",
        cmd::PROMPT_TONE_QUERY => "Prompt Tone Query",
        cmd::PROMPT_TONE_SET => "Prompt Tone Set",
        cmd::HEAD_CALIBRATION => "Head Calibration",
        cmd::HEAD_TRACKING => "Head Tracking",
        cmd::MIC_STATUS_QUERY => "Mic Status Query",
        cmd::MIC_STATUS_SET => "Mic Status Set",
        cmd::BASS_QUERY => "Bass Query",
        cmd::BASS_SET => "Bass Set",
        cmd::ANC_SET => "ANC Mode Set",
        cmd::EQ_PRESET_SET => "EQ Preset Set",
        cmd::VERSION_QUERY => "Firmware Version Query",
        cmd::CLEAR_PAIRING => "Clear Pairing Records",
        cmd::MAC_QUERY => "MAC Address Query",
        cmd::NAME_QUERY => "Device Name Query",
        cmd::NAME_SET => "Device Name Set",
        cmd::ANC_QUERY => "ANC Mode Query",
        cmd::POWER_OFF => "Power Off",
        cmd::BATTERY_QUERY => "Battery Query",
        cmd::AUTO_SHUTDOWN_SET => "Auto-Shutdown Set",
        cmd::AUTO_SHUTDOWN_CANCEL => "Auto-Shutdown Cancel",
        cmd::AUTO_SHUTDOWN_QUERY => "Auto-Shutdown Query",
        cmd::EQ_PRESET_QUERY => "EQ Preset Query",
        cmd::IDLE_POWER_OFF_SET => "Idle Power-Off Set",
        cmd::IDLE_POWER_OFF_QUERY => "Idle Power-Off Query",
        cmd::DEVICE_CAPS_QUERY => "Device Capabilities Query",
        cmd::CONTROL_QUERY => "Controls Query",
        cmd::CONTROL_SET => "Controls Set",
        cmd::DEVICE_STATUS_QUERY => "Device Status Query",
        _ => "Extended Command",
    }
}

/// Complete capability bitmap parsed from `CM_D8` (`interface/client/ec_brean.py:D8Bean`).
#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct D8Capabilities {
    pub loaded: bool,
    pub raw_bytes: Vec<u8>,

    // B0
    pub anc_value: u8,
    pub has_anc: bool,

    // B1..B11
    pub battery_mode: u8,
    pub show_battery: bool,
    pub query_name: bool,
    pub set_name_mode: u8,
    pub query_mac: bool,
    pub query_version: bool,
    pub disconnect_a2dp: bool,
    pub repair: bool,
    pub idle_auto_shutdown: bool,
    pub time_off_mode: u8,
    pub auto_shutdown_timer: bool,
    pub device_off: bool,

    // B13, B16
    pub eq_table_index: u8,
    pub tap_mode: u8,

    // B17
    pub led_settings: bool,
    pub beep_switch: bool,
    pub in_ear_detection: bool,
    pub tap_sensitivity: bool,
    pub beep_volume: bool,
    pub factory_reset: bool,
    pub sound_scene_mode: bool,
    pub box_battery: bool,

    // B18
    pub ldac: bool,
    pub lhdc: bool,
    pub wind_noise: bool,
    pub clear_pairing: bool,
    pub light_color_settings: bool,

    // B19
    pub input_source: bool,
    pub volume_settings: bool,
    pub ambient_light_timer: bool,
    pub ambient_light: bool,

    // B20
    pub sound_space: bool,
    pub prompt_tone_settings: bool,
    pub time_calibration: bool,
    pub multipoint: bool,

    // B21
    pub smart_light: bool,
    pub beep_setting: bool,

    // B22
    pub hd_audio_codec: bool,
    pub light_effect: bool,

    // B23
    pub save_power: bool,
    pub microphone: bool,
    pub channel_config: bool,

    // B25
    pub bass_adjust: bool,
    pub pixel_screen: bool,
}

impl D8Capabilities {
    pub fn parse(payload: &[u8]) -> Self {
        let mut c = Self {
            loaded: !payload.is_empty(),
            raw_bytes: payload.to_vec(),
            ..Default::default()
        };
        if payload.is_empty() {
            return c;
        }
        let bit = |byte_idx: usize, b: u8| -> bool {
            payload
                .get(byte_idx)
                .map(|&v| ((v >> b) & 1) == 1)
                .unwrap_or(false)
        };

        // B0
        c.anc_value = payload[0] & 0x0F;
        c.has_anc = c.anc_value > 0;

        // B1..B11
        if let Some(&v) = payload.get(1) {
            c.battery_mode = v;
            c.show_battery = v != 0;
        }
        c.query_name = payload.get(2) == Some(&1);
        c.set_name_mode = payload.get(3).copied().unwrap_or(0);
        c.query_mac = payload.get(4) == Some(&1);
        c.query_version = payload.get(5) == Some(&1);
        c.disconnect_a2dp = payload.get(6) == Some(&1);
        c.repair = payload.get(7) == Some(&1);
        c.idle_auto_shutdown = payload.get(8) == Some(&1);
        if let Some(&v) = payload.get(9) {
            c.time_off_mode = v;
            c.auto_shutdown_timer = v > 0;
        }
        c.device_off = payload.get(10) == Some(&1);

        // B13, B16
        c.eq_table_index = payload.get(13).copied().unwrap_or(0);
        c.tap_mode = payload.get(16).copied().unwrap_or(0);

        // B17
        c.led_settings = bit(17, 0);
        c.beep_switch = bit(17, 1);
        c.in_ear_detection = bit(17, 2);
        c.tap_sensitivity = bit(17, 3);
        c.beep_volume = bit(17, 4);
        c.factory_reset = bit(17, 5);
        c.sound_scene_mode = bit(17, 6);
        c.box_battery = bit(17, 7);

        // B18
        c.lhdc = bit(18, 1);
        c.ldac = bit(18, 2);
        c.wind_noise = bit(18, 4);
        c.clear_pairing = bit(18, 6);
        c.light_color_settings = bit(18, 7);

        // B19
        c.input_source = bit(19, 0);
        c.volume_settings = bit(19, 1);
        c.ambient_light_timer = bit(19, 3);
        c.ambient_light = bit(19, 7);

        // B20
        c.sound_space = bit(20, 0);
        c.prompt_tone_settings = bit(20, 1);
        c.time_calibration = bit(20, 5) || bit(21, 0) || bit(26, 3);
        c.multipoint = bit(20, 7);

        // B21
        c.smart_light = bit(21, 4);
        c.beep_setting = bit(21, 5);

        // B22
        c.hd_audio_codec = bit(22, 0);
        c.light_effect = bit(22, 1);

        // B23
        c.save_power = bit(23, 0);
        c.microphone = bit(23, 1);
        c.channel_config = bit(23, 7);

        // B25
        c.bass_adjust = bit(25, 1);
        c.pixel_screen = bit(25, 7);

        c
    }

    pub fn supports_lighting(&self) -> bool {
        self.ambient_light || self.light_effect || self.light_color_settings || self.smart_light
    }

    pub fn supports_eq(&self) -> bool {
        self.eq_table_index > 0
    }

    pub fn supports_custom_eq(&self) -> bool {
        eq_presets_for_index(self.eq_table_index)
            .iter()
            .any(|(_, name)| *name == "Custom" || *name == "Audiophile")
    }

    pub fn supports_prompt_tones(&self) -> bool {
        self.beep_volume || self.beep_switch || self.beep_setting || self.prompt_tone_settings
    }

    pub fn supports_rename(&self) -> bool {
        self.set_name_mode > 0
    }
}

/// Mode option entry (wire byte value + English label).
pub type ModeEntry = (u8, &'static str);

/// Official ANC mode tables from `resource/json/source/NoiseReduction.json`.
pub fn anc_modes_for_index(anc_index: u8) -> &'static [ModeEntry] {
    match anc_index {
        0x01 | 0x03 | 0x0C => &[(0x01, "ANC Off"), (0x02, "ANC On"), (0x03, "Ambient Sound")],
        0x02 => &[(0x01, "Ambient Off"), (0x02, "Ambient Sound")],
        0x04 => &[(0x01, "Ambient Sound")],
        0x05 => &[
            (0x01, "ANC Off"),
            (0x02, "High ANC"),
            (0x03, "Medium ANC"),
            (0x04, "Ambient Sound"),
        ],
        0x06 => &[
            (0x01, "Normal"),
            (0x02, "High ANC"),
            (0x03, "Medium ANC"),
            (0x04, "Ambient Sound"),
        ],
        0x07 => &[(0x01, "ANC Off"), (0x02, "ANC On")],
        0x08 => &[
            (0x01, "Normal"),
            (0x02, "High ANC"),
            (0x03, "Medium ANC"),
            (0x04, "Ambient Sound"),
            (0x05, "Vocal Boost"),
            (0x06, "Wind Reduction"),
        ],
        0x09 => &[(0x01, "Normal"), (0x02, "ANC On")],
        0x0A => &[
            (0x01, "Normal"),
            (0x02, "High ANC"),
            (0x03, "Medium ANC"),
            (0x04, "Ambient Sound"),
            (0x05, "Wind Reduction"),
        ],
        0x0B => &[(0x01, "Normal"), (0x02, "Medium ANC")],
        0x0D => &[(0x01, "Normal"), (0x02, "ANC On"), (0x03, "Vocal Boost")],
        0x0E => &[
            (0x01, "ANC Off"),
            (0x02, "Vocal Boost"),
            (0x03, "Medium ANC"),
            (0x04, "High ANC"),
            (0x05, "Adaptive ANC"),
        ],
        0x0F => &[
            (0x01, "High ANC"),
            (0x02, "Medium ANC"),
            (0x03, "Vocal Boost"),
            (0x04, "Normal"),
            (0x05, "Wind Reduction"),
        ],
        0x10 | 0x22 => &[
            (0x01, "High ANC"),
            (0x02, "Medium ANC"),
            (0x03, "Wind Reduction"),
            (0x04, "Ambient Sound"),
            (0x05, "ANC Off"),
        ],
        0x11 => &[(0x01, "Adaptive ANC"), (0x02, "Ambient Sound"), (0x03, "ANC Off")],
        0x12 => &[
            (0x01, "High ANC"),
            (0x02, "Medium ANC"),
            (0x03, "Ambient Sound"),
            (0x04, "ANC Off"),
        ],
        0x13 | 0x1F => &[
            (0x01, "High ANC"),
            (0x02, "Medium ANC"),
            (0x03, "Low ANC"),
            (0x04, "Ambient Sound"),
            (0x05, "Wind Reduction"),
            (0x06, "ANC Off"),
        ],
        0x14 => &[
            (0x01, "High ANC"),
            (0x02, "Wideband ANC"),
            (0x03, "Ambient Sound"),
            (0x04, "ANC Off"),
        ],
        0x15 => &[(0x01, "Medium ANC"), (0x02, "Ambient Sound"), (0x03, "Wind Reduction")],
        0x16 => &[
            (0x01, "High ANC"),
            (0x02, "Wideband ANC"),
            (0x03, "Wind Reduction"),
            (0x04, "Ambient Sound"),
            (0x05, "ANC Off"),
        ],
        0x17 | 0x1C | 0x28 => &[(0x01, "ANC On"), (0x02, "Ambient Sound"), (0x03, "ANC Off")],
        0x18 => &[(0x01, "ANC On"), (0x02, "Ambient Sound"), (0x03, "Wind Reduction")],
        0x19 => &[
            (0x01, "High ANC"),
            (0x02, "Medium ANC"),
            (0x03, "Adaptive ANC"),
            (0x04, "Wind Reduction"),
            (0x05, "Ambient Sound"),
            (0x06, "ANC Off"),
        ],
        0x1A => &[
            (0x01, "High ANC"),
            (0x02, "Low ANC"),
            (0x03, "Wind Reduction"),
            (0x04, "Ambient Sound"),
            (0x05, "ANC Off"),
        ],
        0x1B => &[
            (0x01, "High ANC"),
            (0x02, "Medium ANC"),
            (0x03, "Wideband ANC"),
            (0x04, "Wind Reduction"),
            (0x05, "Ambient Sound"),
            (0x06, "ANC Off"),
        ],
        0x1D | 0x20 => &[
            (0x01, "Adaptive ANC"),
            (0x02, "High ANC"),
            (0x03, "Medium ANC"),
            (0x04, "Ambient Sound"),
            (0x05, "Wind Reduction"),
            (0x06, "ANC Off"),
        ],
        0x1E => &[
            (0x01, "High ANC"),
            (0x02, "Medium ANC"),
            (0x03, "Ambient Sound"),
            (0x04, "Wind Reduction"),
        ],
        0x21 => &[(0x01, "Low ANC"), (0x02, "Ambient Sound")],
        0x23 => &[(0x01, "ANC On"), (0x02, "Ambient Sound")],
        0x24 => &[
            (0x01, "Adaptive ANC"),
            (0x02, "ANC On"),
            (0x03, "Ambient Sound"),
            (0x04, "Wind Reduction"),
            (0x05, "ANC Off"),
        ],
        0x25 => &[(0x01, "Low ANC"), (0x02, "ANC Off")],
        0x26 => &[(0x01, "ANC On"), (0x02, "ANC Off")],
        0x27 => &[(0x01, "Adaptive ANC"), (0x02, "ANC Off")],
        0x29 => &[
            (0x01, "Adaptive ANC"),
            (0x02, "Medium ANC"),
            (0x03, "Ambient Sound"),
            (0x04, "Wind Reduction"),
            (0x05, "ANC Off"),
        ],
        0x2A => &[(0x01, "Medium ANC"), (0x02, "ANC Off")],
        0x2B => &[
            (0x01, "ANC On"),
            (0x02, "Ambient Sound"),
            (0x03, "Wind Reduction"),
            (0x04, "ANC Off"),
        ],
        _ => &[
            (0x01, "High ANC"),
            (0x02, "Medium ANC"),
            (0x03, "Ambient Sound"),
            (0x04, "ANC Off"),
        ],
    }
}

pub fn is_ambient_anc_mode(anc_index: u8, rr: u8) -> bool {
    anc_modes_for_index(anc_index)
        .iter()
        .any(|&(code, label)| code == rr && label.contains("Ambient"))
}

/// Official Sound Scene tables from `resource/json/source/SoundModes.json`.
pub fn sound_modes_for_index(scene_index: u8) -> &'static [ModeEntry] {
    match scene_index {
        0x00 => &[(0x00, "Game Off"), (0x01, "Game On")],
        0x01 => &[(0x00, "Music"), (0x01, "Game")],
        0x02 => &[(0x00, "Music"), (0x01, "Game"), (0x02, "Theater")],
        0x03 | 0x06 | 0x09 | 0x0A | 0x0C => {
            &[(0x00, "Music"), (0x01, "Game"), (0x02, "Spatial Audio")]
        }
        0x04 | 0x08 => &[(0x00, "Music"), (0x01, "Spatial Audio")],
        0x05 => &[(0x00, "Bluetooth"), (0x01, "FM")],
        0x07 => &[
            (0x00, "Music"),
            (0x01, "Game"),
            (0x02, "Sport"),
            (0x03, "Audiobook"),
            (0x04, "Theater"),
        ],
        0x0B => &[
            (0x00, "Music"),
            (0x01, "Game"),
            (0x02, "Sport"),
            (0x03, "Audiobook"),
            (0x04, "Spatial Audio"),
        ],
        0x0D => &[(0x00, "Music"), (0x01, "Game"), (0x02, "Movie")],
        0x0E => &[
            (0x00, "Music"),
            (0x01, "Game"),
            (0x02, "Sport"),
            (0x03, "Spatial Audio"),
        ],
        0x0F => &[(0x00, "Music"), (0x01, "Monitor")],
        0x14 => &[(0x00, "Music"), (0x01, "Game"), (0x02, "Dolby")],
        _ => &[(0x00, "Music"), (0x01, "Game")],
    }
}

/// Official EQ Preset tables from `resource/json/source/EQ.json`.
pub fn eq_presets_for_index(eq_index: u8) -> &'static [ModeEntry] {
    match eq_index {
        0x01 => &[(0x00, "Classic"), (0x01, "Pop"), (0x02, "Classical"), (0x03, "Rock")],
        0x02 => &[
            (0x00, "Classic"),
            (0x01, "Pop"),
            (0x02, "Classical"),
            (0x03, "Rock"),
            (0x04, "Dance"),
            (0x05, "Blues"),
        ],
        0x03 => &[(0x00, "Classic"), (0x01, "Pop"), (0x02, "Rock")],
        0x04 => &[
            (0x00, "Classic"),
            (0x01, "Pop"),
            (0x02, "Classical"),
            (0x03, "Rock"),
            (0x04, "Custom"),
        ],
        0x06 => &[(0x00, "Standard"), (0x01, "Spatial"), (0x02, "Game")],
        0x07 => &[(0x00, "Pure"), (0x01, "Dynamic"), (0x02, "Audiophile")],
        0x08 => &[(0x00, "Pure"), (0x01, "Dynamic"), (0x02, "Spatial"), (0x03, "Audiophile")],
        0x09 => &[(0x00, "Pure"), (0x01, "Hi-Fi"), (0x02, "STAX")],
        0x0A | 0x10 => &[
            (0x00, "Classic"),
            (0x01, "Monitor"),
            (0x02, "Dynamic"),
            (0x03, "Vocal"),
            (0x04, "Custom"),
        ],
        0x0B => &[
            (0x00, "Spatial"),
            (0x01, "Game"),
            (0x02, "Pure"),
            (0x03, "Dynamic"),
            (0x04, "Audiophile"),
        ],
        0x0C | 0x30 => &[
            (0x00, "Music"),
            (0x01, "Game"),
            (0x02, "Movie"),
            (0x03, "Custom"),
        ],
        0x0D => &[(0x00, "Theater"), (0x01, "Game"), (0x02, "Custom")],
        0x0E => &[(0x00, "Music"), (0x01, "Game"), (0x02, "Movie")],
        0x0F => &[(0x00, "Music"), (0x01, "Movie"), (0x02, "Game"), (0x03, "Custom")],
        0x11 => &[(0x00, "Classic"), (0x01, "Bass Boost")],
        0x12 => &[
            (0x00, "Classic"),
            (0x01, "Monitor"),
            (0x02, "Game"),
            (0x03, "Vocal"),
            (0x04, "Custom"),
        ],
        0x13 => &[
            (0x00, "Music"),
            (0x01, "Monitor"),
            (0x02, "Game"),
            (0x03, "Movie"),
            (0x04, "Custom"),
        ],
        0x14 => &[(0x00, "Classic"), (0x01, "Pop"), (0x02, "Bass Boost")],
        0x15 => &[
            (0x00, "Movie"),
            (0x01, "Music"),
            (0x02, "News"),
            (0x03, "Game"),
            (0x04, "Custom"),
        ],
        0x16 => &[(0x00, "Original"), (0x01, "Dynamic"), (0x02, "Monitor"), (0x03, "Audiophile")],
        0x17 => &[(0x00, "Original"), (0x01, "Dynamic"), (0x02, "Electrostatic"), (0x03, "Audiophile")],
        0x18 => &[(0x00, "Classic"), (0x01, "Dynamic"), (0x02, "Custom")],
        0x19 | 0x22 => &[
            (0x00, "Classic"),
            (0x01, "Deep Bass"),
            (0x02, "Vocal"),
            (0x03, "Custom"),
        ],
        0x1A => &[
            (0x00, "Classic"),
            (0x01, "Pop"),
            (0x02, "Classical"),
            (0x03, "Rock"),
            (0x04, "Theater"),
        ],
        0x1B => &[
            (0x00, "Classic"),
            (0x01, "Classical"),
            (0x02, "Deep Bass"),
            (0x03, "Rock"),
            (0x04, "Audiophile"),
        ],
        0x1C => &[(0x00, "Music"), (0x01, "Game"), (0x02, "Movie"), (0x03, "Outdoor")],
        0x1D => &[
            (0x00, "Classic"),
            (0x01, "Bass Boost"),
            (0x02, "Clear Vocal"),
            (0x03, "Treble Boost"),
        ],
        0x1E => &[(0x00, "Monitor"), (0x01, "Music"), (0x02, "Custom")],
        0x1F => &[(0x00, "Pure"), (0x01, "Dynamic"), (0x02, "Vocal"), (0x03, "Deep Bass")],
        0x20 => &[(0x00, "Pure"), (0x01, "Dynamic"), (0x02, "Vocal"), (0x03, "Audiophile")],
        0x21 => &[(0x00, "Pop"), (0x01, "Classical"), (0x02, "Rock"), (0x03, "Custom")],
        0x23 | 0x3D => &[
            (0x00, "Classic"),
            (0x01, "Pop"),
            (0x02, "Classical"),
            (0x03, "Rock"),
            (0x04, "Theater"),
            (0x05, "Custom"),
        ],
        0x24 => &[
            (0x00, "Pure"),
            (0x01, "Dynamic"),
            (0x02, "Vocal"),
            (0x03, "Bass Boost"),
            (0x04, "Treble Boost"),
        ],
        0x25 => &[
            (0x00, "Pure"),
            (0x01, "Dynamic"),
            (0x02, "Vocal"),
            (0x03, "Bass Boost"),
            (0x04, "Treble Boost"),
            (0x05, "Audiophile"),
        ],
        0x26 => &[(0x00, "Concert"), (0x01, "Theater"), (0x02, "Hi-Fi Live")],
        0x27 => &[(0x00, "Movie"), (0x01, "Music"), (0x02, "News"), (0x03, "Game")],
        0x28 => &[
            (0x00, "Music"),
            (0x01, "Party"),
            (0x02, "Audiobook"),
            (0x03, "Movie"),
            (0x04, "Game"),
            (0x05, "Custom"),
        ],
        0x29 => &[
            (0x00, "Music"),
            (0x01, "FPS"),
            (0x02, "RTS"),
            (0x03, "Movie"),
            (0x04, "Custom"),
        ],
        0x2A => &[
            (0x00, "Classic"),
            (0x01, "Deep Bass"),
            (0x02, "Rock"),
            (0x03, "Audiophile"),
        ],
        0x2B => &[
            (0x00, "Standard"),
            (0x01, "Dynamic"),
            (0x02, "Electrostatic"),
            (0x03, "Audiophile"),
        ],
        0x2C => &[
            (0x00, "Music"),
            (0x01, "Movie"),
            (0x02, "Game"),
            (0x03, "Karaoke"),
            (0x04, "Custom"),
        ],
        0x2D => &[
            (0x00, "Pure"),
            (0x01, "Dynamic"),
            (0x02, "Vocal"),
            (0x03, "Deep Bass"),
            (0x04, "Custom"),
        ],
        0x2E => &[
            (0x00, "Classic"),
            (0x01, "Bass Boost"),
            (0x02, "Clear Vocal"),
            (0x03, "Treble Boost"),
            (0x04, "Spatial"),
        ],
        0x31 => &[(0x00, "Jazz"), (0x01, "Rock"), (0x02, "Custom")],
        0x32 => &[
            (0x00, "Classic"),
            (0x01, "Bass Boost"),
            (0x02, "Clear Vocal"),
            (0x03, "Treble Boost"),
            (0x04, "Theater"),
        ],
        0x33 => &[(0x00, "Dynamic"), (0x01, "Custom")],
        0x34 => &[
            (0x00, "Jazz"),
            (0x01, "Rock"),
            (0x02, "Bass"),
            (0x03, "Audiophile"),
        ],
        0x35 => &[
            (0x00, "Classic"),
            (0x01, "Bass Boost"),
            (0x02, "Clear Vocal"),
            (0x03, "Treble Boost"),
            (0x04, "Custom"),
        ],
        0x36 => &[
            (0x00, "Classic"),
            (0x01, "Bass Boost"),
            (0x02, "Clear Vocal"),
            (0x03, "Treble Boost"),
            (0x04, "Spatial"),
            (0x05, "Custom"),
        ],
        0x37 => &[
            (0x00, "Dynamic"),
            (0x01, "Vocal"),
            (0x02, "Bass Boost"),
            (0x03, "Treble Boost"),
            (0x04, "Audiophile"),
        ],
        0x38 => &[
            (0x00, "Pure"),
            (0x01, "Dynamic"),
            (0x02, "Vocal"),
            (0x03, "Deep Bass"),
            (0x04, "Audiophile"),
        ],
        0x39 => &[
            (0x00, "Classic"),
            (0x01, "Bass Boost"),
            (0x02, "Clear Vocal"),
            (0x03, "Treble Boost"),
            (0x04, "Spatial"),
            (0x05, "Privacy"),
        ],
        0x3A => &[
            (0x00, "Classic"),
            (0x01, "Pop"),
            (0x02, "Classical"),
            (0x03, "Rock"),
            (0x04, "Spatial"),
        ],
        0x3B => &[
            (0x00, "Classic"),
            (0x01, "Bass Boost"),
            (0x02, "Clear Vocal"),
            (0x03, "Treble Boost"),
            (0x04, "Audiophile"),
        ],
        0x3C => &[
            (0x00, "Bass Boost"),
            (0x01, "Clear Vocal"),
            (0x02, "Treble Boost"),
            (0x03, "Custom"),
        ],
        0x3E => &[
            (0x00, "Classic"),
            (0x01, "Bass Boost"),
            (0x02, "Clear Vocal"),
            (0x03, "Treble Boost"),
            (0x04, "Theater"),
            (0x05, "Custom"),
        ],
        0x3F => &[
            (0x00, "Music"),
            (0x01, "Party"),
            (0x02, "Audiobook"),
            (0x03, "Game"),
            (0x04, "Custom"),
        ],
        0x40 => &[
            (0x00, "EDIFIER"),
            (0x01, "Dynamic"),
            (0x02, "Vocal"),
            (0x03, "Deep Bass"),
            (0x04, "Audiophile"),
        ],
        0x41 => &[
            (0x00, "Music"),
            (0x01, "Game"),
            (0x02, "Movie"),
            (0x04, "Virtual Surround"),
        ],
        0x42 => &[
            (0x00, "Classic"),
            (0x01, "Bass Boost"),
            (0x02, "Clear Vocal"),
            (0x03, "Treble Boost"),
            (0x04, "Spatial"),
            (0x05, "Audiophile"),
        ],
        _ => &[
            (0x00, "Classic"),
            (0x01, "Pop"),
            (0x02, "Classical"),
            (0x03, "Rock"),
            (0x04, "Custom"),
        ],
    }
}

/// Payload encryption modes negotiated via `CM_65` (`driver/common.py`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EncryptionMode {
    None,
    XorA5,
    BitInvert,
    Xtea([u32; 4]),
}

impl EncryptionMode {
    pub fn from_byte(code: u8) -> Self {
        match code {
            0x10 => Self::XorA5,
            0x30 => Self::BitInvert,
            0x31 => Self::Xtea([0x4809_1A48, 0x11E9_AB14, 0xD663_BD87, 0x3D93_0000]),
            _ => Self::None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::None => "Plaintext (0x00)",
            Self::XorA5 => "XOR 0xA5 (0x10)",
            Self::BitInvert => "Bitwise NOT (0x30)",
            Self::Xtea(_) => "XTEA-32 (0x31)",
        }
    }

    pub fn encrypt(&self, payload: &[u8]) -> Vec<u8> {
        match self {
            Self::None => payload.to_vec(),
            Self::XorA5 => payload.iter().map(|b| b ^ XOR_ENCRYPTION_KEY).collect(),
            Self::BitInvert => payload.iter().map(|b| !b).collect(),
            Self::Xtea(key) => xtea_encrypt_padded(payload, key),
        }
    }

    pub fn decrypt(&self, payload: &[u8]) -> Vec<u8> {
        match self {
            Self::None => payload.to_vec(),
            Self::XorA5 => payload.iter().map(|b| b ^ XOR_ENCRYPTION_KEY).collect(),
            Self::BitInvert => payload.iter().map(|b| !b).collect(),
            Self::Xtea(key) => xtea_decrypt_padded(payload, key),
        }
    }
}

fn xtea_encrypt_block(v: [u32; 2], key: &[u32; 4]) -> [u32; 2] {
    let mut v0 = v[0];
    let mut v1 = v[1];
    let mut sum: u32 = 0;
    for _ in 0..32 {
        v0 = v0.wrapping_add(
            (((v1 << 4) ^ (v1 >> 5)).wrapping_add(v1))
                ^ sum.wrapping_add(key[(sum & 3) as usize]),
        );
        sum = sum.wrapping_add(XTEA_DELTA);
        v1 = v1.wrapping_add(
            (((v0 << 4) ^ (v0 >> 5)).wrapping_add(v0))
                ^ sum.wrapping_add(key[((sum >> 11) & 3) as usize]),
        );
    }
    [v0, v1]
}

fn xtea_decrypt_block(v: [u32; 2], key: &[u32; 4]) -> [u32; 2] {
    let mut v0 = v[0];
    let mut v1 = v[1];
    let mut sum: u32 = XTEA_DELTA.wrapping_mul(32);
    for _ in 0..32 {
        v1 = v1.wrapping_sub(
            (((v0 << 4) ^ (v0 >> 5)).wrapping_add(v0))
                ^ sum.wrapping_add(key[((sum >> 11) & 3) as usize]),
        );
        sum = sum.wrapping_sub(XTEA_DELTA);
        v0 = v0.wrapping_sub(
            (((v1 << 4) ^ (v1 >> 5)).wrapping_add(v1))
                ^ sum.wrapping_add(key[(sum & 3) as usize]),
        );
    }
    [v0, v1]
}

fn xtea_encrypt_padded(data: &[u8], key: &[u32; 4]) -> Vec<u8> {
    let mut buf = data.to_vec();
    while buf.len() % 8 != 0 {
        buf.push(0);
    }
    let mut out = Vec::with_capacity(buf.len());
    for chunk in buf.chunks_exact(8) {
        let v0 = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let v1 = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        let [e0, e1] = xtea_encrypt_block([v0, v1], key);
        out.extend_from_slice(&e0.to_be_bytes());
        out.extend_from_slice(&e1.to_be_bytes());
    }
    out
}

fn xtea_decrypt_padded(data: &[u8], key: &[u32; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks_exact(8) {
        let v0 = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let v1 = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        let [d0, d1] = xtea_decrypt_block([v0, v1], key);
        out.extend_from_slice(&d0.to_be_bytes());
        out.extend_from_slice(&d1.to_be_bytes());
    }
    out
}

/// Compute Edifier 8-bit additive checksum over all bytes in `bytes`.
pub fn sum_crc(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |acc, &b| acc.wrapping_add(b))
}

/// Build raw Edifier BLE packet (`[0xAA, 0xEC/0xED, cmd, len_hi, len_lo, payload..., crc]`).
pub fn build_ble_frame(
    channel: u8,
    cmd_index: u8,
    payload: &[u8],
    enc: EncryptionMode,
) -> Vec<u8> {
    let encoded_payload = if cmd_index == cmd::BASE_INFO_QUERY || payload.is_empty() {
        payload.to_vec()
    } else {
        enc.encrypt(payload)
    };
    let len = encoded_payload.len();
    let mut raw = Vec::with_capacity(6 + len);
    raw.push(TX_HEADER);
    raw.push(channel);
    raw.push(cmd_index);
    raw.push(((len >> 8) & 0xFF) as u8);
    raw.push((len & 0xFF) as u8);
    raw.extend_from_slice(&encoded_payload);
    let crc = sum_crc(&raw);
    raw.push(crc);
    raw
}

/// Build a 64-byte USB HID output report (`0x2E` prefix + BLE core frame, zero-padded).
pub fn build_hid_frame(
    channel: u8,
    cmd_index: u8,
    payload: &[u8],
    enc: EncryptionMode,
) -> [u8; HID_REPORT_LEN] {
    let core = build_ble_frame(channel, cmd_index, payload, enc);
    let mut report = [0u8; HID_REPORT_LEN];
    report[0] = TX_REPORT_ID;
    let copy_len = core.len().min(HID_REPORT_LEN - 1);
    report[1..1 + copy_len].copy_from_slice(&core[..copy_len]);
    report
}

/// Parsed inbound packet from either USB HID or Bluetooth LE.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ParsedFrame {
    pub header: u8,
    pub channel: u8,
    pub cmd_index: u8,
    pub payload: Vec<u8>,
    pub crc_valid: bool,
}

/// Parse an inbound BLE GATT notification (`[0xBB|0xCC, 0xEC|0xED, cmd, len_hi, len_lo, payload..., crc]`).
pub fn parse_ble_frame(data: &[u8], enc: EncryptionMode) -> Option<ParsedFrame> {
    if data.len() < 6 {
        return None;
    }
    let header = data[0];
    if header != RX_HEADER_BB && header != RX_HEADER_CC && header != TX_HEADER {
        return None;
    }
    let channel = data[1];
    let cmd_index = data[2];
    let len = ((data[3] as usize) << 8) | (data[4] as usize);
    if 5 + len > data.len() {
        return None;
    }
    let raw_payload = &data[5..5 + len];
    let payload = if cmd_index == cmd::BASE_INFO_QUERY || raw_payload.is_empty() {
        raw_payload.to_vec()
    } else {
        enc.decrypt(raw_payload)
    };
    let crc_valid = if 5 + len < data.len() {
        data[5 + len] == sum_crc(&data[..5 + len])
    } else {
        true
    };
    Some(ParsedFrame {
        header,
        channel,
        cmd_index,
        payload,
        crc_valid,
    })
}

/// Parse an inbound 64-byte USB HID report (`0x2F`/`0x55` prefix + BLE core frame).
pub fn parse_hid_frame(data: &[u8], enc: EncryptionMode) -> Option<ParsedFrame> {
    if data.len() < 7 {
        return None;
    }
    if data[0] != RX_REPORT_ID_PRIMARY && data[0] != RX_REPORT_ID_ALT {
        return None;
    }
    parse_ble_frame(&data[1..], enc)
}

/// High-level payload builders matching `SoundHomeModel` & `ec_splice.py`.
pub fn payload_volume(volume: u8) -> Vec<u8> {
    vec![volume]
}

pub fn payload_eq_preset(preset_index: u8) -> Vec<u8> {
    vec![preset_index]
}

/// Exact ANC set payload (`SoundHomeModel.update_anc` L133-138):
/// `[current_anc_index, rr_1based]` (+ optional `ambient_db`).
pub fn payload_anc(anc_index: u8, mode_rr: u8, ambient_db: Option<i8>) -> Vec<u8> {
    if let Some(db) = ambient_db {
        vec![anc_index, mode_rr, db as u8]
    } else {
        vec![anc_index, mode_rr]
    }
}

/// Exact Sound Scene set payload (`SoundHomeModel.set_scene_selected` L172):
/// `[selected_rr, current_scene_index]`.
pub fn payload_sound_mode(selected_rr: u8, scene_index: u8) -> Vec<u8> {
    vec![selected_rr, scene_index]
}

pub fn payload_ambient_light(
    array_index: u8,
    light_index: u8,
    r: u8,
    g: u8,
    b: u8,
    brightness: u8,
    speed: u8,
    mode: u8,
) -> Vec<u8> {
    vec![array_index, light_index, r, g, b, brightness, speed, mode]
}

pub fn payload_auto_shutdown(minutes: u16) -> Vec<u8> {
    vec![((minutes >> 8) & 0xFF) as u8, (minutes & 0xFF) as u8]
}

pub fn payload_input_source(source_index: u8) -> Vec<u8> {
    vec![source_index]
}

pub fn payload_prompt_level(level: u8) -> Vec<u8> {
    vec![level]
}

pub fn payload_prompt_tone_toggle(index: u8, tone_type: u8, enabled: bool) -> Vec<u8> {
    vec![index, tone_type, u8::from(enabled)]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EqBandWire {
    pub index: u8,
    pub filter_type: u8,
    pub freq_hz: u16,
    pub gain_db: f32,
    pub q: f32,
}

pub fn payload_custom_eq(
    eq_type: u8,
    bands: &[EqBandWire],
    timestamp: u32,
    name: &str,
) -> Vec<u8> {
    let compact_4b = matches!(eq_type, 2 | 3 | 7 | 16 | 18);
    let stride = if compact_4b { 4 } else { 6 };
    let mut out = Vec::with_capacity(2 + bands.len() * stride + 4 + name.len());
    out.push(eq_type);
    out.push(bands.len() as u8);
    for b in bands {
        let gain_byte = (b.gain_db.round() as i8) as u8;
        if compact_4b {
            out.push(b.index);
            out.push(((b.freq_hz >> 8) & 0xFF) as u8);
            out.push((b.freq_hz & 0xFF) as u8);
            out.push(gain_byte);
        } else {
            let q_byte = ((b.q * 10.0).round().clamp(5.0, 20.0)) as u8;
            out.push(b.index);
            out.push(b.filter_type);
            out.push(((b.freq_hz >> 8) & 0xFF) as u8);
            out.push((b.freq_hz & 0xFF) as u8);
            out.push(gain_byte);
            out.push(q_byte);
        }
    }
    out.extend_from_slice(&timestamp.to_be_bytes());
    out.extend_from_slice(name.as_bytes());
    out
}

pub fn format_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hid_and_ble_frame_roundtrip() {
        let ble_d8 = build_ble_frame(CHANNEL_PRIMARY, cmd::DEVICE_CAPS_QUERY, &[], EncryptionMode::None);
        assert_eq!(ble_d8, vec![0xAA, 0xEC, 0xD8, 0x00, 0x00, 0x6E]);

        let tx = build_hid_frame(CHANNEL_PRIMARY, cmd::VOLUME_SET, &[20], EncryptionMode::None);
        assert_eq!(tx[0], TX_REPORT_ID);
        assert_eq!(tx[1], TX_HEADER);
        assert_eq!(tx[2], CHANNEL_PRIMARY);
        assert_eq!(tx[3], cmd::VOLUME_SET);
        assert_eq!(tx[6], 20);
        let expected_crc = (0xAAu16 + 0xEC + 0x67 + 0 + 1 + 20) as u8;
        assert_eq!(tx[7], expected_crc);

        let enc = EncryptionMode::XorA5;
        let enc_payload = enc.encrypt(&[32, 20]);
        let mut rx = vec![RX_REPORT_ID_PRIMARY, RX_HEADER_BB, CHANNEL_PRIMARY, cmd::VOLUME_QUERY, 0, 2];
        rx.extend_from_slice(&enc_payload);
        let crc = sum_crc(&rx[1..]);
        rx.push(crc);

        let parsed = parse_hid_frame(&rx, enc).expect("valid HID frame");
        assert!(parsed.crc_valid);
        assert_eq!(parsed.payload, vec![32, 20]);
    }

    #[test]
    fn xtea_roundtrip() {
        let enc = EncryptionMode::from_byte(0x31);
        let plain = b"EDIFIER_TEST_PKT";
        let cipher = enc.encrypt(plain);
        assert_ne!(cipher, plain);
        let decoded = enc.decrypt(&cipher);
        assert_eq!(&decoded[..plain.len()], plain);
    }

    #[test]
    fn sound_mode_and_anc_payloads_include_table_index() {
        assert_eq!(payload_sound_mode(0x01, 0x03), vec![0x01, 0x03]);
        assert_eq!(payload_anc(0x19, 0x05, Some(2)), vec![0x19, 0x05, 0x02]);
        assert_eq!(payload_anc(0x10, 0x01, None), vec![0x10, 0x01]);
    }
}
