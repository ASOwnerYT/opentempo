//! Native OS system tray / macOS menu bar integration via `tray-icon`.
//!
//! Renders the open-licensed Lucide `headphones.svg` icon cleanly via `resvg`
//! and uses the platform's native menu bar / tray menu (`NSStatusBar` + `NSMenu`
//! on macOS, Win32 tray on Windows, AppIndicator / StatusNotifier on Linux).

use tray_icon::menu::{
    CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{Icon as TrayIconImage, TrayIcon, TrayIconBuilder};
use usvg::{TreeParsing, TreeTextToPath};

use crate::protocol::ModeEntry;

const TRAY_SVG: &[u8] = include_bytes!("../assets/icons/headphones.svg");

#[derive(Debug, Clone)]
pub enum TrayAction {
    ShowWindow,
    Quit,
    SetAnc(u8),
    SetSoundMode(u8),
    SetEq(u8),
}

pub struct TrayStateSnapshot {
    pub status_line: String,
    pub anc_modes: Vec<(u8, &'static str)>,
    pub anc_current: u8,
    pub sound_modes: Vec<(u8, &'static str)>,
    pub sound_current: u8,
    pub eq_modes: Vec<(u8, &'static str)>,
    pub eq_current: u8,
}

pub struct NativeTray {
    tray: TrayIcon,
    id_show: MenuId,
    id_quit: MenuId,
    anc_items: Vec<(MenuId, u8, CheckMenuItem)>,
    sound_items: Vec<(MenuId, u8, CheckMenuItem)>,
    eq_items: Vec<(MenuId, u8, CheckMenuItem)>,
    last_structure_sig: String,
    last_anc: u8,
    last_sound: u8,
    last_eq: u8,
}

impl NativeTray {
    pub fn new() -> Result<Self, String> {
        let icon = rasterize_tray_icon(32)?;
        let id_show = MenuId::new("opentempo.show");
        let id_quit = MenuId::new("opentempo.quit");

        let menu = Menu::new();
        let status_item = MenuItem::new("OpenTempo — Disconnected", false, None);
        let show_item = MenuItem::with_id(id_show.clone(), "Show OpenTempo", true, None);
        let quit_item = MenuItem::with_id(id_quit.clone(), "Quit OpenTempo", true, None);
        let _ = menu.append(&status_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&show_item);
        let _ = menu.append(&quit_item);

        let mut builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("OpenTempo")
            .with_icon(icon);

        #[cfg(target_os = "macos")]
        {
            builder = builder.with_icon_as_template(true);
        }

        let tray = builder
            .build()
            .map_err(|e| format!("Tray icon creation failed: {e}"))?;

        Ok(Self {
            tray,
            id_show,
            id_quit,
            anc_items: Vec::new(),
            sound_items: Vec::new(),
            eq_items: Vec::new(),
            last_structure_sig: String::new(),
            last_anc: u8::MAX,
            last_sound: u8::MAX,
            last_eq: u8::MAX,
        })
    }

    /// Keep the native tray menu structure and radio-style checkmarks synchronized.
    pub fn sync_state(&mut self, snap: &TrayStateSnapshot) {
        let structure_sig = format!(
            "{}|{:?}|{:?}|{:?}",
            snap.status_line, snap.anc_modes, snap.sound_modes, snap.eq_modes
        );
        if structure_sig != self.last_structure_sig {
            self.last_structure_sig = structure_sig;
            self.rebuild_menu(snap);
        } else {
            // Update checkmarks in-place (and re-assert radio state if OS toggled an active item off)
            if self.last_anc != snap.anc_current {
                self.set_group_checked(&self.anc_items, snap.anc_current);
                self.last_anc = snap.anc_current;
            }
            if self.last_sound != snap.sound_current {
                self.set_group_checked(&self.sound_items, snap.sound_current);
                self.last_sound = snap.sound_current;
            }
            if self.last_eq != snap.eq_current {
                self.set_group_checked(&self.eq_items, snap.eq_current);
                self.last_eq = snap.eq_current;
            }
        }
    }

    fn set_group_checked(&self, items: &[(MenuId, u8, CheckMenuItem)], selected: u8) {
        for &(_, val, ref item) in items {
            item.set_checked(val == selected);
        }
    }

    fn rebuild_menu(&mut self, snap: &TrayStateSnapshot) {
        let menu = Menu::new();
        let status_item = MenuItem::new(&snap.status_line, false, None);
        let _ = menu.append(&status_item);
        let _ = menu.append(&PredefinedMenuItem::separator());

        self.anc_items.clear();
        if !snap.anc_modes.is_empty() {
            let sub = Submenu::new("Noise Control", true);
            for &(rr, label) in &snap.anc_modes {
                let id = MenuId::new(format!("opentempo.anc.{rr}"));
                let item =
                    CheckMenuItem::with_id(id.clone(), label, true, rr == snap.anc_current, None);
                let _ = sub.append(&item);
                self.anc_items.push((id, rr, item));
            }
            let _ = menu.append(&sub);
        }

        self.sound_items.clear();
        if !snap.sound_modes.is_empty() {
            let sub = Submenu::new("Sound Scene Mode", true);
            for &(rr, label) in &snap.sound_modes {
                let id = MenuId::new(format!("opentempo.scene.{rr}"));
                let item =
                    CheckMenuItem::with_id(id.clone(), label, true, rr == snap.sound_current, None);
                let _ = sub.append(&item);
                self.sound_items.push((id, rr, item));
            }
            let _ = menu.append(&sub);
        }

        self.eq_items.clear();
        if !snap.eq_modes.is_empty() {
            let sub = Submenu::new("Equalizer", true);
            for &(eq_id, label) in &snap.eq_modes {
                let id = MenuId::new(format!("opentempo.eq.{eq_id}"));
                let item =
                    CheckMenuItem::with_id(id.clone(), label, true, eq_id == snap.eq_current, None);
                let _ = sub.append(&item);
                self.eq_items.push((id, eq_id, item));
            }
            let _ = menu.append(&sub);
        }

        if !snap.anc_modes.is_empty()
            || !snap.sound_modes.is_empty()
            || !snap.eq_modes.is_empty()
        {
            let _ = menu.append(&PredefinedMenuItem::separator());
        }

        let show_item = MenuItem::with_id(self.id_show.clone(), "Show OpenTempo", true, None);
        let quit_item = MenuItem::with_id(self.id_quit.clone(), "Quit OpenTempo", true, None);
        let _ = menu.append(&show_item);
        let _ = menu.append(&quit_item);

        self.last_anc = snap.anc_current;
        self.last_sound = snap.sound_current;
        self.last_eq = snap.eq_current;

        self.tray.set_menu(Some(Box::new(menu)));
        let _ = self.tray.set_tooltip(Some(&snap.status_line));
    }

    pub fn poll_actions(&mut self) -> Vec<TrayAction> {
        let mut out = Vec::new();
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if ev.id == self.id_show {
                out.push(TrayAction::ShowWindow);
            } else if ev.id == self.id_quit {
                out.push(TrayAction::Quit);
            } else if let Some(&(_, rr, _)) = self.anc_items.iter().find(|(id, _, _)| *id == ev.id)
            {
                // Enforce radio-group behavior so clicking the active option twice never unchecks it
                self.set_group_checked(&self.anc_items, rr);
                self.last_anc = rr;
                out.push(TrayAction::SetAnc(rr));
            } else if let Some(&(_, rr, _)) =
                self.sound_items.iter().find(|(id, _, _)| *id == ev.id)
            {
                self.set_group_checked(&self.sound_items, rr);
                self.last_sound = rr;
                out.push(TrayAction::SetSoundMode(rr));
            } else if let Some(&(_, eq, _)) = self.eq_items.iter().find(|(id, _, _)| *id == ev.id) {
                self.set_group_checked(&self.eq_items, eq);
                self.last_eq = eq;
                out.push(TrayAction::SetEq(eq));
            }
        }
        out
    }
}

pub fn slice_to_owned(slice: &[ModeEntry]) -> Vec<(u8, &'static str)> {
    slice.to_vec()
}

fn rasterize_tray_icon(size: u32) -> Result<TrayIconImage, String> {
    let opt = usvg::Options::default();
    let mut tree = usvg::Tree::from_data(TRAY_SVG, &opt)
        .map_err(|e| format!("SVG parse failed: {e}"))?;
    tree.convert_text(&usvg::fontdb::Database::new());
    let rtree = resvg::Tree::from_usvg(&tree);
    let mut pixmap = tiny_skia::Pixmap::new(size, size)
        .ok_or_else(|| "Failed to allocate tray icon pixmap".to_string())?;
    let sx = size as f32 / rtree.size.width();
    let sy = size as f32 / rtree.size.height();
    let transform = tiny_skia::Transform::from_scale(sx, sy);
    rtree.render(transform, &mut pixmap.as_mut());
    TrayIconImage::from_rgba(pixmap.take(), size, size)
        .map_err(|e| format!("Tray icon RGBA failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_svg_rasterizes_cleanly() {
        let icon = rasterize_tray_icon(32);
        assert!(icon.is_ok(), "tray icon rasterize failed: {:?}", icon.err());
    }
}
