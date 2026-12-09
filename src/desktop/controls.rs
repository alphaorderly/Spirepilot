use super::theme;
use eframe::egui::{Context, ViewportCommand, ViewportId};
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Copy)]
pub enum Command {
    Settings,
    Guide,
    Quit,
}

pub struct Controls {
    receiver: Receiver<Command>,
    pub warnings: Vec<String>,
    #[cfg(any(windows, target_os = "macos"))]
    _tray: Option<tray_icon::TrayIcon>,
}

impl Controls {
    pub fn new(ctx: &Context, en: bool, smoke: bool) -> Self {
        let (send, receiver) = mpsc::channel();
        let mut result = Self {
            receiver,
            warnings: vec![],
            #[cfg(any(windows, target_os = "macos"))]
            _tray: None,
        };
        if smoke {
            return result;
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            use tray_icon::{
                menu::{Menu, MenuEvent, MenuItem},
                Icon, TrayIconBuilder,
            };
            let publish = {
                let ctx = ctx.clone();
                move |action| {
                    if matches!(action, Command::Settings) {
                        reveal(&ctx);
                    }
                    let _ = send.send(action);
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
            };
            let menu = Menu::new();
            let settings = MenuItem::new(theme::tr(en, "설정 열기", "Open settings"), true, None);
            let guide = MenuItem::new(
                theme::tr(en, "가이드 표시 전환", "Toggle guide"),
                true,
                None,
            );
            let quit = MenuItem::new(theme::tr(en, "종료", "Quit"), true, None);
            let actions = [
                (settings.id().clone(), Command::Settings),
                (guide.id().clone(), Command::Guide),
                (quit.id().clone(), Command::Quit),
            ];
            let icon = theme::icon();
            let create_tray = || -> Result<tray_icon::TrayIcon, String> {
                menu.append_items(&[&settings, &guide, &quit])
                    .map_err(|e| e.to_string())?;
                let icon = Icon::from_rgba(icon.rgba, icon.width, icon.height)
                    .map_err(|e| e.to_string())?;
                TrayIconBuilder::new()
                    .with_tooltip("Spire Visor")
                    .with_icon(icon)
                    .with_menu(Box::new(menu))
                    .with_menu_on_left_click(true)
                    .build()
                    .map_err(|e| e.to_string())
            };
            match create_tray() {
                Ok(tray) => {
                    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
                        if let Some((_, action)) = actions.iter().find(|(id, _)| *id == event.id) {
                            publish(*action);
                        }
                    }));
                    result._tray = Some(tray);
                }
                Err(err) => result.warnings.push(err),
            }
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = (ctx, en, send);
        result
    }
    pub fn pending(&self) -> Vec<Command> {
        self.receiver.try_iter().collect()
    }
}

pub fn reveal(ctx: &Context) {
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(true));
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
}
