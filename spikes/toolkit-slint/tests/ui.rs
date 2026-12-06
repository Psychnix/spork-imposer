// SPDX-License-Identifier: GPL-3.0-or-later

//! UI tests through Slint's element queries (accessibility tree, actions, key events) on a
//! headless platform with the software renderer. No display or GPU is needed.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use slint::Rgb8Pixel;
use slint::SharedString;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, PlatformError, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, PhysicalSize};
use spike_core::commands::{Action, Panel};
use spike_core::config::Config;
use spike_core::session::{Session, Theme as SessionTheme};
use spike_core::units::PT_PER_MM;
use toolkit_slint::{App, MainWindow, Strings, Theme, Ui};

type Windows = Rc<RefCell<Vec<Rc<MinimalSoftwareWindow>>>>;

struct TestPlatform {
    windows: Windows,
}

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        window.set_size(PhysicalSize::new(1280, 800));
        self.windows.borrow_mut().push(window.clone());
        Ok(window)
    }
}

struct Harness {
    app: Rc<App>,
    windows: Windows,
}

impl Harness {
    fn new() -> Self {
        let windows: Windows = Rc::default();
        slint::platform::set_platform(Box::new(TestPlatform {
            windows: windows.clone(),
        }))
        .expect("platform");
        let config = Config::parse(Vec::<String>::new()).expect("config");
        let app = App::new(Session::new(), config).expect("app");
        app.show().expect("show");
        let harness = Self { app, windows };
        harness.pump();
        harness
    }

    fn main(&self) -> &MainWindow {
        self.app.main_window()
    }

    /// Lets Slint update timers, create conditional elements and lay out.
    fn pump(&self) {
        for _ in 0..2 {
            slint::platform::update_timers_and_animations();
            for window in self.windows.borrow().iter() {
                // The adapter owns the physical size: keep 1280 × 800 logical px at any scale.
                let scale = window.window().scale_factor();
                window.set_size(PhysicalSize::new(
                    (1280.0 * scale).round() as u32,
                    (800.0 * scale).round() as u32,
                ));
                let size = window.window().size();
                let mut buffer = vec![Rgb8Pixel::default(); (size.width * size.height) as usize];
                window.draw_if_needed(|renderer| {
                    renderer.render(&mut buffer, size.width as usize);
                });
            }
        }
    }

    fn key(&self, text: impl Into<SharedString>) {
        let text = text.into();
        let window = self.main().window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        self.pump();
    }

    fn chord_ctrl(&self, key: &str) {
        let window = self.main().window();
        let control: SharedString = slint::platform::Key::Control.into();
        window.dispatch_event(WindowEvent::KeyPressed {
            text: control.clone(),
        });
        self.key(key);
        window.dispatch_event(WindowEvent::KeyReleased { text: control });
        self.pump();
    }

    fn type_text(&self, text: &str) {
        for ch in text.chars() {
            self.key(ch.to_string());
        }
    }

    fn field(&self) -> ElementHandle {
        ElementHandle::find_by_accessible_label(self.main(), "Bundsteg")
            .find(|e| e.accessible_role() == Some(AccessibleRole::TextInput))
            .expect("Bundsteg field")
    }
}

/// All elements below `root`. The query visits an item once per way of reaching it, so the
/// result is de-duplicated by role, label, position and size.
fn all_elements(root: &impl ComponentHandle) -> Vec<ElementHandle> {
    let mut seen = std::collections::HashSet::new();
    ElementQuery::from_root(root)
        .match_descendants()
        .find_all()
        .into_iter()
        .filter(|e| {
            let pos = e.absolute_position();
            let size = e.size();
            seen.insert(format!(
                "{:?}|{:?}|{:?}|{}|{}|{}|{}|{:?}",
                e.accessible_role(),
                e.accessible_label(),
                e.type_name(),
                pos.x,
                pos.y,
                size.width,
                size.height,
                e.id()
            ))
        })
        .collect()
}

fn labelled(root: &impl ComponentHandle, label: &str) -> Vec<ElementHandle> {
    let mut seen = std::collections::HashSet::new();
    ElementHandle::find_by_accessible_label(root, label)
        .filter(|e| {
            seen.insert(format!(
                "{:?}|{:?}|{:?}",
                e.accessible_role(),
                e.absolute_position(),
                e.id()
            ))
        })
        .collect()
}

fn role_name(role: Option<AccessibleRole>) -> String {
    role.map_or_else(|| "?".to_owned(), |r| format!("{r:?}"))
}

/// Dumps the nodes of the accessibility tree as text. Repeating items (page rows, cells) are
/// listed three times and then summarised.
fn dump_tree(root: &impl ComponentHandle) -> String {
    let all = all_elements(root);
    let mut out = String::new();
    let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
    for element in all {
        let role = element.accessible_role();
        if matches!(role, None | Some(AccessibleRole::None)) {
            continue;
        }
        let role = role_name(role);
        let label = element.accessible_label().unwrap_or_default();
        let value = element.accessible_value().unwrap_or_default();
        let repeating = matches!(role.as_str(), "ListItem" | "Button")
            && (label.starts_with("Nutzen") || label.starts_with("Befehl"));
        if repeating {
            let count = counts.entry(role.clone()).or_default();
            *count += 1;
            if *count > 3 {
                continue;
            }
        }
        out.push_str(&format!("{role} \"{label}\""));
        if !value.is_empty() {
            out.push_str(&format!(" value=\"{value}\""));
        }
        if let Some(description) = element.accessible_description().filter(|d| !d.is_empty()) {
            out.push_str(&format!(" description=\"{description}\""));
        }
        if let Some(selected) = element.accessible_item_selected() {
            out.push_str(&format!(" selected={selected}"));
        }
        if let Some(checked) = element.accessible_checked() {
            out.push_str(&format!(" checked={checked}"));
        }
        out.push('\n');
    }
    for (role, count) in counts {
        if count > 3 {
            out.push_str(&format!(
                "… {} more {role} nodes (cells / page rows)\n",
                count - 3
            ));
        }
    }
    out
}

#[test]
fn panels_are_in_the_accessibility_tree() {
    let h = Harness::new();
    for (title, role) in [
        ("Seiten", AccessibleRole::Navigation),
        ("Bogen", AccessibleRole::Main),
        ("Inspector", AccessibleRole::Complementary),
    ] {
        let nodes = labelled(h.main(), title);
        assert!(
            nodes.iter().any(|n| n.accessible_role() == Some(role)),
            "no node \"{title}\" with role {role:?} ({} candidates)",
            nodes.len()
        );
    }
    let strings = h.main().global::<Strings>();
    assert_eq!(strings.get_panel_pages().as_str(), Panel::Pages.title());
    assert_eq!(strings.get_panel_sheet().as_str(), Panel::Sheet.title());
    assert_eq!(
        strings.get_panel_inspector().as_str(),
        Panel::Inspector.title()
    );
    let dump = dump_tree(h.main());
    println!("{dump}");
    let path = snapshot_dir().join("a11y-main.txt");
    std::fs::write(path, dump).expect("write dump");
}

#[test]
fn gutter_field_evaluates_expressions() {
    let h = Harness::new();
    let field = h.field();
    assert_eq!(field.accessible_value().as_deref(), Some("5 mm"));

    h.main().invoke_focus_gutter();
    h.pump();
    assert!(h.main().get_gutter_focused());
    // Select all, then type over the old text.
    h.chord_ctrl("a");
    h.type_text("10 mm + 2 cm");
    h.key(slint::platform::Key::Return);
    let gutter = h.app.session().snapshot().gutter_pt;
    assert!((gutter - 30.0 * PT_PER_MM).abs() < 1e-6, "gutter {gutter}");
    assert_eq!(h.field().accessible_value().as_deref(), Some("30 mm"));
    assert!(error_nodes(&h).is_empty());

    // Invalid input: the error is shown, the session keeps 30 mm, the typed text stays.
    h.chord_ctrl("a");
    h.type_text("2 furlong");
    h.key(slint::platform::Key::Return);
    let errors = error_nodes(&h);
    assert_eq!(errors.len(), 1, "{errors:?}");
    println!("error text: {}", errors[0]);
    let gutter = h.app.session().snapshot().gutter_pt;
    assert!((gutter - 30.0 * PT_PER_MM).abs() < 1e-6);
    assert_eq!(h.field().accessible_value().as_deref(), Some("2 furlong"));
    assert!(
        h.field()
            .accessible_description()
            .is_some_and(|d| !d.is_empty()),
        "error is associated as description"
    );

    // Esc reverts the text and clears the error.
    h.key(slint::platform::Key::Escape);
    assert_eq!(h.field().accessible_value().as_deref(), Some("30 mm"));
    assert!(error_nodes(&h).is_empty());

    // A valid expression outside 0–50 mm is refused like invalid input.
    for text in ["6 cm", "-1 mm"] {
        h.chord_ctrl("a");
        h.type_text(text);
        h.key(slint::platform::Key::Return);
        let errors = error_nodes(&h);
        assert_eq!(
            errors,
            [format!("⚠ {}", toolkit_slint::texts::GUTTER_RANGE)],
            "{text}"
        );
        let gutter = h.app.session().snapshot().gutter_pt;
        assert!(
            (gutter - 30.0 * PT_PER_MM).abs() < 1e-6,
            "{text}: gutter {gutter}"
        );
        h.key(slint::platform::Key::Escape);
    }
}

fn error_nodes(h: &Harness) -> Vec<String> {
    all_elements(h.main())
        .into_iter()
        .filter(|e| e.accessible_role() == Some(AccessibleRole::Text))
        .filter_map(|e| e.accessible_label())
        .filter(|l| l.starts_with('⚠'))
        .map(|l| l.to_string())
        .collect()
}

#[test]
fn palette_moves_focus_to_the_gutter_field() {
    let h = Harness::new();
    assert!(!h.main().global::<Ui>().get_palette_open());
    h.chord_ctrl("k");
    assert!(h.main().global::<Ui>().get_palette_open(), "Strg+K opens");
    assert!(!labelled(h.main(), "Befehlspalette").is_empty());
    h.type_text("bundsteg");
    h.key(slint::platform::Key::Return);
    assert!(!h.main().global::<Ui>().get_palette_open());
    assert!(h.main().get_gutter_focused());

    // Esc closes the palette without running anything.
    h.chord_ctrl("k");
    assert!(h.main().global::<Ui>().get_palette_open());
    h.key(slint::platform::Key::Escape);
    assert!(!h.main().global::<Ui>().get_palette_open());
}

#[test]
fn selecting_a_page_updates_session_and_second_window() {
    let h = Harness::new();
    let row = labelled(h.main(), "Nutzen 5 – Seite 5")
        .into_iter()
        .find(|e| e.accessible_role() == Some(AccessibleRole::ListItem))
        .expect("list item");
    row.invoke_accessible_default_action();
    h.pump();
    assert_eq!(h.app.session().snapshot().selected, Some(4));
    assert_eq!(h.main().global::<Ui>().get_selected(), 4);

    h.app.execute(Action::OpenSecondWindow);
    h.pump();
    let second = h.app.second_window().expect("second window");
    assert_eq!(second.global::<Ui>().get_selected(), 4, "mirrored on open");

    // A click path in the second window updates the session and the main window.
    let cell = labelled(&second, "Nutzen 6")
        .into_iter()
        .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
        .expect("cell in second window");
    cell.invoke_accessible_default_action();
    h.pump();
    assert_eq!(h.app.session().snapshot().selected, Some(5));
    assert_eq!(h.main().global::<Ui>().get_selected(), 5);
    assert_eq!(second.global::<Ui>().get_selected(), 5);

    // Theme and scale are mirrored, too.
    h.app.execute(Action::ToggleTheme);
    h.app.execute(Action::UiScale(150));
    h.pump();
    assert!(!second.global::<Theme>().get_dark());
    assert!(!h.main().global::<Theme>().get_dark());
    assert_eq!(second.global::<Ui>().get_ui_scale(), 150);
    assert!((second.window().scale_factor() - 1.5).abs() < 1e-3);
    assert!((h.main().window().scale_factor() - 1.5).abs() < 1e-3);
    assert_eq!(h.app.session().snapshot().theme, SessionTheme::Light);

    // Selection changes in the session reach both windows (gutter re-lays the sheet).
    h.app.session().update(|s| s.gutter_pt = 12.0 * PT_PER_MM);
    h.app.refresh();
    let ui = second.global::<Ui>();
    assert!(f64::from(ui.get_sheet_w()) > 0.0);
    assert_eq!(h.main().global::<Ui>().get_gutter_text().as_str(), "12 mm");

    // The second window moves to a monitor with scale 2: the system sets its factor.
    // The next session change keeps that monitor scale and adds the UI scale on top,
    // without touching the main window.
    second
        .window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });
    h.app.session().update(|s| s.selected = Some(1));
    h.app.refresh();
    h.pump();
    assert!((second.window().scale_factor() - 3.0).abs() < 1e-3);
    assert!((h.main().window().scale_factor() - 1.5).abs() < 1e-3);
    h.app.execute(Action::UiScale(100));
    h.pump();
    assert!((second.window().scale_factor() - 2.0).abs() < 1e-3);
    assert!((h.main().window().scale_factor() - 1.0).abs() < 1e-3);
}

#[test]
fn thumbnail_events_fill_the_cells() {
    use spike_core::thumbs::Event;
    let h = Harness::new();
    let image = spork_render::Image {
        width: 4,
        height: 6,
        rgba: vec![200; 4 * 6 * 4],
    };
    h.app.handle_event(Event::Opened {
        pages: 1024,
        at: std::time::Duration::ZERO,
    });
    h.app.handle_event(Event::Thumb {
        slot: 2,
        page: 2,
        image,
        at: std::time::Duration::ZERO,
    });
    h.pump();
    let cells = h.main().global::<Ui>().get_cells();
    use slint::Model;
    assert!(!cells.row_data(0).expect("row").has_image);
    let cell = cells.row_data(2).expect("row");
    assert!(cell.has_image);
    // 4:6 fitted into a 105:148 cell keeps the cell height or width.
    assert!(cell.iw <= cell.w + 1e-3 && cell.ih <= cell.h + 1e-3);
}

fn snapshot_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots");
    std::fs::create_dir_all(&dir).expect("snapshot dir");
    dir
}

#[test]
fn main_window_snapshot_dark() {
    let h = Harness::new();
    h.app.session().update(|s| s.selected = Some(4));
    h.app.refresh();
    h.pump();
    let window = h.windows.borrow()[0].clone();
    let size = window.window().size();
    let (w, hgt) = (size.width as usize, size.height as usize);
    assert_eq!((w, hgt), (1280, 800));
    let mut buffer = vec![Rgb8Pixel::default(); w * hgt];
    window.request_redraw();
    window.draw_if_needed(|renderer| {
        renderer.render(&mut buffer, w);
    });
    let rgb: Vec<u8> = buffer.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    compare_snapshot("main-dark-1280x800", w as u32, hgt as u32, &rgb);
}

fn write_png(path: &Path, w: u32, h: u32, rgb: &[u8]) {
    let file = std::fs::File::create(path).expect("create png");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .expect("png header")
        .write_image_data(rgb)
        .expect("png data");
}

fn read_png(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let file = std::fs::File::open(path).ok()?;
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    buffer.truncate(info.buffer_size());
    (info.color_type == png::ColorType::Rgb).then_some((info.width, info.height, buffer))
}

/// Snapshot policy: `SPORK_SNAPSHOTS` unset or `lenient` writes the new image and a diff next to
/// the baseline and passes with a warning; `require` fails on any mismatch or missing baseline.
fn compare_snapshot(name: &str, w: u32, h: u32, rgb: &[u8]) {
    let require = std::env::var("SPORK_SNAPSHOTS").is_ok_and(|v| v == "require");
    let dir = snapshot_dir();
    let baseline = dir.join(format!("{name}.png"));
    let Some((bw, bh, base)) = read_png(&baseline) else {
        if require {
            panic!("baseline {} missing", baseline.display());
        }
        write_png(&baseline, w, h, rgb);
        println!(
            "WARNING: baseline {} did not exist and was created",
            baseline.display()
        );
        return;
    };
    let mut differing = 0_usize;
    let mut diff = vec![0_u8; rgb.len()];
    if (bw, bh) == (w, h) {
        for (i, (a, b)) in rgb.chunks(3).zip(base.chunks(3)).enumerate() {
            let delta = a
                .iter()
                .zip(b)
                .map(|(x, y)| x.abs_diff(*y))
                .max()
                .unwrap_or(0);
            if delta > 16 {
                differing += 1;
                diff[i * 3] = 255;
            } else {
                diff[i * 3 + 1] = a[1] / 4;
            }
        }
    } else {
        differing = usize::MAX;
    }
    let allowed = (w as usize * h as usize) / 500; // 0.2 % of the pixels (font rasterisation)
    if differing > allowed {
        write_png(&dir.join(format!("{name}.new.png")), w, h, rgb);
        if differing != usize::MAX {
            write_png(&dir.join(format!("{name}.diff.png")), w, h, &diff);
        }
        println!("WARNING: snapshot differs: {name} ({differing} pixels)");
        assert!(!require, "snapshot {name} differs ({differing} pixels)");
    } else {
        println!("snapshot {name}: ok ({differing} differing pixels)");
    }
}
