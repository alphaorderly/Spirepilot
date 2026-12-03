use super::theme;
use eframe::egui::{Context, ViewportCommand, ViewportId};
use std::sync::mpsc::{self, Receiver};

pub const COMBAT_SHORTCUT: &str = if cfg!(target_os = "macos") {
    "Opt+Shift+R"
} else {
    "Alt+Shift+R"
};

#[derive(Clone, Copy)]
pub enum Command {
    Settings,
    History,
    Guide,
    Details,
    CombatPlan,
    Quit,
}

pub struct Controls {
    receiver: Receiver<Command>,
    pub warnings: Vec<String>,
    #[cfg(any(windows, target_os = "macos"))]
    _tray: Option<tray_icon::TrayIcon>,
    #[cfg(any(windows, target_os = "macos"))]
    hotkeys: Option<global_hotkey::GlobalHotKeyManager>,
    #[cfg(any(windows, target_os = "macos"))]
    shortcuts: Vec<(global_hotkey::hotkey::HotKey, Command, bool)>,
    active_shortcuts: (bool, bool),
}

impl Controls {
    pub fn new(ctx: &Context, en: bool, smoke: bool) -> Self {
        let (send, receiver) = mpsc::channel();
        let mut result = Self {
            receiver,
            warnings: vec![],
            #[cfg(any(windows, target_os = "macos"))]
            _tray: None,
            #[cfg(any(windows, target_os = "macos"))]
            hotkeys: None,
            #[cfg(any(windows, target_os = "macos"))]
            shortcuts: vec![],
            active_shortcuts: (false, false),
        };
        if smoke {
            return result;
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            use global_hotkey::{
                hotkey::{Code, HotKey, Modifiers},
                GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
            };
            use tray_icon::{
                menu::{Menu, MenuEvent, MenuItem},
                Icon, TrayIconBuilder,
            };
            let publish = {
                let ctx = ctx.clone();
                move |action| {
                    if matches!(action, Command::Settings | Command::History) {
                        reveal(&ctx);
                    }
                    let _ = send.send(action);
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
            };
            match GlobalHotKeyManager::new() {
                Ok(manager) => {
                    let mut actions = vec![];
                    for (code, action) in [
                        (Code::KeyG, Command::Guide),
                        (Code::KeyR, Command::CombatPlan),
                        (Code::KeyD, Command::Details),
                        (Code::KeyC, Command::History),
                    ] {
                        let key = HotKey::new(Some(Modifiers::ALT | Modifiers::SHIFT), code);
                        actions.push((key.id(), action));
                        result.shortcuts.push((key, action, false));
                    }
                    let send = publish.clone();
                    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
                        if event.state == HotKeyState::Pressed {
                            if let Some((_, action)) =
                                actions.iter().find(|(id, _)| *id == event.id)
                            {
                                send(*action);
                            }
                        }
                    }));
                    result.hotkeys = Some(manager);
                }
                Err(err) => result.warnings.push(err.to_string()),
            }
            let menu = Menu::new();
            let settings = MenuItem::new(theme::tr(en, "설정 열기", "Open settings"), true, None);
            let history = MenuItem::new(
                theme::tr(en, "선택 기록 및 복기", "Decision history"),
                true,
                None,
            );
            let guide = MenuItem::new(
                theme::tr(en, "가이드 표시 전환", "Toggle guide"),
                true,
                None,
            );
            let quit = MenuItem::new(theme::tr(en, "종료", "Quit"), true, None);
            let actions = [
                (settings.id().clone(), Command::Settings),
                (history.id().clone(), Command::History),
                (guide.id().clone(), Command::Guide),
                (quit.id().clone(), Command::Quit),
            ];
            let icon = theme::icon();
            let create_tray = || -> Result<tray_icon::TrayIcon, String> {
                menu.append_items(&[&settings, &history, &guide, &quit])
                    .map_err(|e| e.to_string())?;
                let icon = Icon::from_rgba(icon.rgba, icon.width, icon.height)
                    .map_err(|e| e.to_string())?;
                TrayIconBuilder::new()
                    .with_tooltip("Spiresmith")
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
    pub fn sync_shortcuts(&mut self, active: bool, combat: bool) {
        if (active, combat) == self.active_shortcuts {
            return;
        }
        self.active_shortcuts = (active, combat);
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(manager) = &self.hotkeys {
            for (key, command, registered) in &mut self.shortcuts {
                let active = if matches!(command, Command::CombatPlan) { combat } else { active };
                if active == *registered {
                    continue;
                }
                let result = if active {
                    manager.register(*key)
                } else {
                    manager.unregister(*key)
                };
                match result {
                    Ok(()) => *registered = active,
                    Err(e) => {
                        let reason = e.to_string();
                        if !self.warnings.contains(&reason) {
                            self.warnings.push(reason);
                        }
                    }
                }
            }
        }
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
