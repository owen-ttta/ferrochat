#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod markdown;
mod net;
mod theme;
mod ui;
mod voice;

use eframe::egui::{self, vec2, Color32, FontData, FontDefinitions, FontFamily, Stroke};
use theme::*;

struct FerroChat(app::App);

impl eframe::App for FerroChat {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.ui_root(ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.0.save(storage);
    }

    fn on_exit(&mut self) {
        self.0.leave_voice();
    }
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    // macOS Thai UI font (covers Thai + Latin) as the primary font; egui's bundled
    // fonts remain as fallback for emoji & symbols. egui >= 0.38 shapes text with
    // HarfRust so Thai vowels and tone marks are positioned correctly.
    let candidates = [
        "/System/Library/Fonts/Supplemental/Thonburi.ttc",
        "/System/Library/Fonts/Thonburi.ttc",
        "/System/Library/Fonts/ThonburiUI.ttc",
        "/System/Library/Fonts/Supplemental/SukhumvitSet.ttc",
        "/System/Library/Fonts/Supplemental/Ayuthaya.ttf",
    ];
    let mut bold_list = vec![];
    if let Some((path, bytes)) = candidates.iter().find_map(|p| std::fs::read(p).ok().map(|b| (*p, b))) {
        let bytes = std::sync::Arc::new(bytes);
        fonts.font_data.insert("thai".into(), std::sync::Arc::new(FontData::from_owned((*bytes).clone())));
        if path.ends_with(".ttc") {
            // Thonburi.ttc: [0] Regular, [1] Bold, [2] Light
            let mut b = FontData::from_owned((*bytes).clone());
            b.index = 1;
            fonts.font_data.insert("thai-bold".into(), std::sync::Arc::new(b));
            bold_list.push("thai-bold".to_string());
        }
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "thai".into());
        fonts.families.entry(FontFamily::Monospace).or_default().push("thai".into());
    }
    // Lucide vector icon font (used across all UI controls, zero emoji)
    let lucide = FontData::from_static(lucide_icons::LUCIDE_FONT_BYTES)
        .tweak(egui::FontTweak { y_offset_factor: 0.08, ..Default::default() });
    fonts.font_data.insert("lucide".into(), std::sync::Arc::new(lucide));
    fonts.families.insert(FontFamily::Name("lucide".into()), vec!["lucide".into()]);
    fonts.families.entry(FontFamily::Proportional).or_default().push("lucide".into());

    // "bold" family: bold face first, then everything Proportional has (always defined)
    bold_list.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
    fonts.families.insert(FontFamily::Name("bold".into()), bold_list);
    ctx.set_fonts(fonts);
}

fn setup_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = BG_FLOAT;
    v.extreme_bg_color = BG_INPUT;
    v.faint_bg_color = BG_HOVER;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = LINK;
    v.window_corner_radius = egui::CornerRadius::same(16);
    v.window_stroke = Stroke::new(1.0, GLASS_BORDER_STRONG);
    v.window_shadow = egui::Shadow { offset: [0, 12], blur: 32, spread: 2, color: Color32::from_black_alpha(140) };
    v.menu_corner_radius = egui::CornerRadius::same(12);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, GLASS_BORDER);
    v.widgets.noninteractive.corner_radius = egui::CornerRadius::same(10);
    v.widgets.inactive.weak_bg_fill = BG_INPUT;
    v.widgets.inactive.bg_fill = BG_INPUT;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, GLASS_BORDER);
    v.widgets.inactive.corner_radius = egui::CornerRadius::same(10);
    v.widgets.hovered.weak_bg_fill = BG_SELECTED;
    v.widgets.hovered.bg_fill = BG_SELECTED;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, GLASS_BORDER_STRONG);
    v.widgets.hovered.corner_radius = egui::CornerRadius::same(10);
    v.widgets.active.weak_bg_fill = ACCENT.gamma_multiply(0.35);
    v.widgets.active.bg_fill = ACCENT.gamma_multiply(0.35);
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.corner_radius = egui::CornerRadius::same(10);
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 5.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
    });
    let _ = Color32::WHITE;
}

#[cfg(target_os = "macos")]
fn apply_macos_frosted_glass(cc: &eframe::CreationContext<'_>) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSAutoresizingMaskOptions, NSColor, NSView,
        NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
        NSWindowOrderingMode,
    };
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Ok(handle) = cc.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };

    unsafe {
        let view: &NSView = appkit.ns_view.cast().as_ref();

        if let Some(window) = view.window() {
            window.setOpaque(false);
            window.setBackgroundColor(Some(&NSColor::clearColor()));
            if let Some(dark) = NSAppearance::appearanceNamed(NSAppearanceNameDarkAqua) {
                window.setAppearance(Some(&dark));
            }
        }

        // Insert NSVisualEffectView as a sibling strictly BELOW WinitView inside NSThemeFrame.
        // Adding it as a subview of WinitView would composite the blur layer ABOVE WinitView's
        // CAMetalLayer and blur all UI text and controls.
        let Some(superview) = view.superview() else {
            return;
        };
        let effect = NSVisualEffectView::initWithFrame(mtm.alloc(), view.frame());
        effect.setMaterial(NSVisualEffectMaterial::HUDWindow);
        effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        effect.setState(NSVisualEffectState::Active);
        effect.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        superview.addSubview_positioned_relativeTo(&effect, NSWindowOrderingMode::Below, Some(view));
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Kora")
            .with_inner_size([1320.0, 820.0])
            .with_min_inner_size([960.0, 600.0])
            .with_drag_and_drop(true)
            .with_transparent(true)
            .with_fullsize_content_view(true)
            .with_title_shown(false)
            .with_titlebar_shown(false),
        ..Default::default()
    };
    eframe::run_native(
        "Kora",
        options,
        Box::new(|cc| {
            #[cfg(target_os = "macos")]
            apply_macos_frosted_glass(cc);
            setup_fonts(&cc.egui_ctx);
            setup_style(&cc.egui_ctx);
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(FerroChat(app::App::new(cc))))
        }),
    )
}

#[cfg(test)]
mod ui_tests;
