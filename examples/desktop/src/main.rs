use agent_cli_maintenance::{MaintenanceClient, Requirements, Version, providers};
use eframe::egui;
use maintenance_desktop_example::{Controller, State};
use std::time::Duration;

struct App {
    host: Controller,
    provider: &'static str,
    minimum: String,
    smoke: bool,
    smoke_started: bool,
    smoke_done: bool,
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.host.poll();
        if ctx.input(|input| input.viewport().close_requested())
            && self.host.state() != State::Closed
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.host.request_close(Duration::from_secs(10));
        }
        if self.smoke && !self.smoke_started {
            self.host.inspect().expect("smoke inspection submission");
            self.smoke_started = true;
        } else if self.smoke
            && self.smoke_started
            && self.host.state() == State::Idle
            && !self.smoke_done
        {
            assert!(
                self.host.message.starts_with("Selected "),
                "{}",
                self.host.message
            );
            self.smoke_done = true;
            // Exercise the actual native close-request event on the next frame.
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(10.0, 8.0);
            ui.spacing_mut().button_padding = egui::vec2(9.0, 5.0);
            ui.heading(format!("{} · CLI maintenance", self.provider));
            ui.label("Review a plan before explicitly authorizing installation or update.");
            ui.add_enabled_ui(self.host.state() == State::Idle, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Optional minimum version:");
                    ui.text_edit_singleline(&mut self.minimum);
                });
                let requirements = || -> Result<Requirements, String> {
                    Ok(Requirements {
                        minimum: if self.minimum.trim().is_empty() {
                            None
                        } else {
                            Some(Version::parse(self.minimum.trim()).map_err(|e| e.to_string())?)
                        },
                        ..Default::default()
                    })
                };
                ui.horizontal(|ui| {
                    if ui.button("Inspect").clicked()
                        && let Err(error) = self.host.inspect()
                    {
                        self.host.message = error.to_string();
                    }
                    if ui.button("Plan installation").clicked() {
                        match requirements() {
                            Ok(r) => {
                                if let Err(e) = self.host.plan_install(r) {
                                    self.host.message = e.to_string();
                                }
                            }
                            Err(e) => self.host.message = e,
                        }
                    }
                    if ui.button("Plan update").clicked() {
                        match requirements() {
                            Ok(r) => {
                                if let Err(e) = self.host.plan_update(r) {
                                    self.host.message = e.to_string();
                                }
                            }
                            Err(e) => self.host.message = e,
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.host.can_install(),
                            egui::Button::new("Confirm installation"),
                        )
                        .clicked()
                        && let Err(e) = self.host.confirm_install()
                    {
                        self.host.message = e.to_string();
                    }
                    if ui
                        .add_enabled(self.host.can_update(), egui::Button::new("Confirm update"))
                        .clicked()
                        && let Err(e) = self.host.confirm_update()
                    {
                        self.host.message = e.to_string();
                    }
                });
            });
            if ui
                .add_enabled(
                    self.host.state() == State::Busy,
                    egui::Button::new("Cancel operation"),
                )
                .clicked()
            {
                self.host.cancel();
            }
            if self.host.state() == State::CloseFailed
                && ui.button("Wait for cleanup again").clicked()
            {
                self.host.request_close(Duration::from_secs(10));
            }
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.label(&self.host.message);
                for phase in &self.host.progress {
                    ui.label(phase);
                }
            });
        });
        if self.host.state() == State::Closed {
            if self.smoke {
                println!("desktop window and cleanup passed");
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(Duration::from_millis(25));
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut target = providers::CODEX;
    let mut smoke = false;
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--claude" => target = providers::CLAUDE_CODE,
            "--smoke-test" => smoke = true,
            _ => {
                return Err(
                    format!("Unknown option: {argument}; use --claude or --smoke-test").into(),
                );
            }
        }
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let host = Controller::new(
        MaintenanceClient::from_process()?,
        runtime.handle().clone(),
        target,
    );
    eframe::run_native(
        "CLI maintenance host",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([720.0, 520.0]),
            ..Default::default()
        },
        Box::new(move |_| {
            Ok(Box::new(App {
                host,
                provider: target.name,
                minimum: String::new(),
                smoke,
                smoke_started: false,
                smoke_done: false,
            }))
        }),
    )?;
    // The close event keeps the window alive until client shutdown has confirmed cleanup.
    runtime.shutdown_timeout(Duration::from_secs(1));
    Ok(())
}

#[test]
fn native_renderer_has_a_compiled_backend() {
    assert!(!eframe::wgpu::Instance::enabled_backend_features().is_empty());
}
