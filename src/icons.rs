//! Open-licensed Lucide icon set (ISC License — see assets/icons/LICENSE-LUCIDE).
//!
//! All icons are bundled as static SVG bytes and rasterized crisply by `egui_extras`.

use egui::{Color32, Image, ImageSource, Ui, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Icon {
    AudioLines,
    Battery,
    BatteryCharging,
    Bell,
    Bluetooth,
    Check,
    ChevronRight,
    Clock,
    Code,
    Ear,
    Gamepad,
    Headphones,
    Mic,
    MicOff,
    Music,
    Orbit,
    PlugZap,
    Power,
    RadioReceiver,
    RefreshCw,
    RotateCcw,
    Settings,
    Shield,
    ShieldOff,
    SlidersHorizontal,
    Sparkles,
    Speaker,
    Sun,
    Terminal,
    Trash,
    Usb,
    Volume2,
    VolumeX,
    Wind,
}

impl Icon {
    pub fn source(self) -> ImageSource<'static> {
        match self {
            Self::AudioLines => egui::include_image!("../assets/icons/audio-lines.svg"),
            Self::Battery => egui::include_image!("../assets/icons/battery.svg"),
            Self::BatteryCharging => egui::include_image!("../assets/icons/battery-charging.svg"),
            Self::Bell => egui::include_image!("../assets/icons/bell.svg"),
            Self::Bluetooth => egui::include_image!("../assets/icons/bluetooth.svg"),
            Self::Check => egui::include_image!("../assets/icons/check.svg"),
            Self::ChevronRight => egui::include_image!("../assets/icons/chevron-right.svg"),
            Self::Clock => egui::include_image!("../assets/icons/clock.svg"),
            Self::Code => egui::include_image!("../assets/icons/code.svg"),
            Self::Ear => egui::include_image!("../assets/icons/ear.svg"),
            Self::Gamepad => egui::include_image!("../assets/icons/gamepad-2.svg"),
            Self::Headphones => egui::include_image!("../assets/icons/headphones.svg"),
            Self::Mic => egui::include_image!("../assets/icons/mic.svg"),
            Self::MicOff => egui::include_image!("../assets/icons/mic-off.svg"),
            Self::Music => egui::include_image!("../assets/icons/music.svg"),
            Self::Orbit => egui::include_image!("../assets/icons/orbit.svg"),
            Self::PlugZap => egui::include_image!("../assets/icons/plug-zap.svg"),
            Self::Power => egui::include_image!("../assets/icons/power.svg"),
            Self::RadioReceiver => egui::include_image!("../assets/icons/radio-receiver.svg"),
            Self::RefreshCw => egui::include_image!("../assets/icons/refresh-cw.svg"),
            Self::RotateCcw => egui::include_image!("../assets/icons/rotate-ccw.svg"),
            Self::Settings => egui::include_image!("../assets/icons/settings.svg"),
            Self::Shield => egui::include_image!("../assets/icons/shield.svg"),
            Self::ShieldOff => egui::include_image!("../assets/icons/shield-off.svg"),
            Self::SlidersHorizontal => egui::include_image!("../assets/icons/sliders-horizontal.svg"),
            Self::Sparkles => egui::include_image!("../assets/icons/sparkles.svg"),
            Self::Speaker => egui::include_image!("../assets/icons/speaker.svg"),
            Self::Sun => egui::include_image!("../assets/icons/sun.svg"),
            Self::Terminal => egui::include_image!("../assets/icons/terminal.svg"),
            Self::Trash => egui::include_image!("../assets/icons/trash-2.svg"),
            Self::Usb => egui::include_image!("../assets/icons/usb.svg"),
            Self::Volume2 => egui::include_image!("../assets/icons/volume-2.svg"),
            Self::VolumeX => egui::include_image!("../assets/icons/volume-x.svg"),
            Self::Wind => egui::include_image!("../assets/icons/wind.svg"),
        }
    }

    pub fn image(self, size: f32, tint: Color32) -> Image<'static> {
        let src = if size >= 40.0 {
            match self {
                Self::Headphones => egui::ImageSource::Bytes {
                    uri: "bytes://lucide-lg/headphones.svg".into(),
                    bytes: egui::load::Bytes::Static(include_bytes!(
                        "../assets/icons/headphones.svg"
                    )),
                },
                Self::Speaker => egui::ImageSource::Bytes {
                    uri: "bytes://lucide-lg/speaker.svg".into(),
                    bytes: egui::load::Bytes::Static(include_bytes!("../assets/icons/speaker.svg")),
                },
                Self::RadioReceiver => egui::ImageSource::Bytes {
                    uri: "bytes://lucide-lg/radio-receiver.svg".into(),
                    bytes: egui::load::Bytes::Static(include_bytes!(
                        "../assets/icons/radio-receiver.svg"
                    )),
                },
                _ => self.source(),
            }
        } else {
            self.source()
        };
        Image::new(src)
            .fit_to_exact_size(Vec2::splat(size))
            .tint(tint)
    }
}

pub fn show_icon(ui: &mut Ui, icon: Icon, size: f32, tint: Color32) {
    ui.add(icon.image(size, tint));
}
