//! Nur zum Testen (`--features devtools`): spielt Eingaben ab, misst Zeiten, macht Bildschirmfotos.
//!
//! `PAPIERFENSTER_SCRIPT="wait 2; shot a.png; scroll -40 600; click 300 300; quit"`

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::{
    Context, Event, Key, Modifiers, MouseWheelUnit, PointerButton, RawInput, TouchPhase, ViewportCommand,
    pos2, vec2,
};

#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl eframe::egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[derive(Default)]
pub struct Script {
    steps: VecDeque<String>,
    wait: Option<Instant>,
    scroll: Option<(f32, u32)>,
    /// Nächste Seite, die geöffnet werden soll.
    pub page: Option<String>,
    /// Schnellsuche umschalten, wie mit dem Tastenkürzel.
    pub quick: bool,
}

impl Script {
    pub fn from_env() -> Self {
        let text = std::env::var("PAPIERFENSTER_SCRIPT").unwrap_or_default();
        let steps = text.split(';').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
        Self { steps, ..Self::default() }
    }

    pub fn busy(&self) -> bool {
        !self.steps.is_empty() || self.scroll.is_some() || self.wait.is_some()
    }

    pub fn inject(&mut self, ctx: &Context, input: &mut RawInput) {
        if let Some((dy, left)) = self.scroll {
            input.events.push(Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, dy),
                phase: TouchPhase::Move,
                modifiers: Modifiers::NONE,
                source: eframe::egui::MouseWheelSource::Trackpad,
            });
            self.scroll = (left > 1).then_some((dy, left - 1));
            return;
        }
        if let Some(until) = self.wait {
            if Instant::now() < until {
                return;
            }
            self.wait = None;
        }
        let Some(step) = self.steps.pop_front() else { return };
        let p: Vec<&str> = step.split_whitespace().collect();
        let n = |i: usize| p.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        match p[0] {
            "wait" => self.wait = Some(Instant::now() + Duration::from_secs_f32(n(1))),
            "scroll" => self.scroll = Some((n(1), n(2) as u32)),
            "move" => input.events.push(Event::PointerMoved(pos2(n(1), n(2)))),
            "pinch" => input.events.push(Event::Zoom(n(1))),
            "text" => input.events.push(Event::Text(step["text ".len()..].to_owned())),
            "click" => {
                let pos = pos2(n(1), n(2));
                input.events.push(Event::PointerMoved(pos));
                for pressed in [true, false] {
                    input.events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    });
                }
            }
            "key" => {
                if let Some(key) = Key::from_name(p[1]) {
                    input.events.push(Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: if p.len() > 2 { Modifiers::COMMAND } else { Modifiers::NONE },
                    });
                }
            }
            "shot" => {
                let path = p[1].to_owned();
                ctx.request_screenshot(move |image| {
                    let [w, h] = image.resolution();
                    let data: Vec<u8> = image.pixels().iter().flat_map(|c| c.to_array()).collect();
                    if let Err(e) =
                        image::save_buffer(&path, &data, w as u32, h as u32, image::ColorType::Rgba8)
                    {
                        eprintln!("{path}: {e}");
                    }
                });
                self.wait = Some(Instant::now() + Duration::from_millis(300));
            }
            "close" => ctx.send_viewport_cmd(ViewportCommand::Close),
            // Echte Tasten durch das Menü: `cmd a`, `cmd v`
            "cmd" => crate::mac::press_command(p[1], if p[1] == "v" { 9 } else { 0 }),
            "quick" => self.quick = true,
            "show" => crate::mac::show_window(),
            "page" => self.page = Some(p[1].to_owned()),
            "drop" => input.dropped_files.push(std::sync::Arc::new(Dropped(p[1].into()))),
            "quit" => crate::mac::quit(),
            other => eprintln!("Unbekannter Schritt: {other}"),
        }
    }
}
