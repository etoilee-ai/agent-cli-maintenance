//! The example's controller owns UI policy; it uses only the library's public API.
use agent_cli_maintenance::{
    Cancellation, CliInstallAction, CliInstallPlan, Error, ExecutionOptions, MaintenanceClient,
    OperationHandle, OperationOptions, PlannedUpdate, Requirements, Target,
};
use std::{
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};
use tokio::runtime::Handle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    Busy,
    Closing,
    CloseFailed,
    Closed,
}
enum Outcome {
    Message(String),
    UpdatePlan(Box<PlannedUpdate>),
    InstallPlan(CliInstallPlan, Requirements),
}
enum Event {
    Progress(String),
    Finished(Result<Outcome, Error>),
    Closed(Result<(), agent_cli_maintenance::shutdown::ShutdownError>),
}
/// Only the UI thread mutates this controller. Worker results arrive through a channel.
pub struct Controller {
    client: MaintenanceClient,
    runtime: Handle,
    target: Target<'static>,
    state: State,
    active: Option<Cancellation>,
    update: Option<PlannedUpdate>,
    install: Option<Requirements>,
    sender: Sender<Event>,
    receiver: Receiver<Event>,
    pub message: String,
    pub progress: Vec<String>,
}

fn update_summary(plan: &PlannedUpdate) -> String {
    let installation = &plan.plan().installation;
    let mut lines = vec![];
    if !installation.plan.automatic {
        lines.push("Manual update required".to_owned());
        if let Some(reason) = installation.plan.reason {
            lines.push(format!("Reason: {reason:?}"));
        }
    } else if plan.plan().target_key.is_none() {
        lines.push("Cannot confirm the target. Inspect and plan again.".into());
    } else {
        lines.push("Review the selected CLI before confirming".into());
    }
    if let Some(path) = &installation.executable {
        lines.push(format!("Executable: {}", path.display()));
    }
    if let Some(method) = installation.method {
        lines.push(format!("Update method: {method:?}"));
    }
    if let Some(version) = &plan.requirements().minimum {
        lines.push(format!("Minimum version: {version}"));
    }
    if let Some(version) = &plan.requirements().channel_version {
        lines.push(format!("Channel version: {version}"));
    }
    for command in &installation.plan.commands {
        if installation.method.is_some() {
            lines.push(format!("Command: {}", command.command));
        } else {
            lines.push(format!(
                "Possible alternative ({:?}): {}",
                command.method, command.command
            ));
        }
    }
    lines.join("\n")
}

impl Controller {
    pub fn new(client: MaintenanceClient, runtime: Handle, target: Target<'static>) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            client,
            runtime,
            target,
            state: State::Idle,
            active: None,
            update: None,
            install: None,
            sender,
            receiver,
            message: "Inspect or prepare an installation/update plan.".into(),
            progress: vec![],
        }
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn can_update(&self) -> bool {
        self.state == State::Idle
            && self.update.as_ref().is_some_and(|p| {
                p.plan().installation.plan.automatic && p.plan().target_key.is_some()
            })
    }
    pub fn can_install(&self) -> bool {
        self.state == State::Idle && self.install.is_some()
    }
    fn ready(&self) -> Result<(), Error> {
        if self.state != State::Idle {
            return Err(Error::Message("The host is busy or closing".into()));
        }
        Ok(())
    }
    fn observe(&mut self, operation: OperationHandle<Outcome>) {
        self.state = State::Busy;
        self.update = None;
        self.install = None;
        self.progress.clear();
        self.message = "Working…".into();
        self.active = Some(operation.cancellation());
        let sender = self.sender.clone();
        self.runtime.spawn(async move {
            let _ = sender.send(Event::Finished(operation.wait().await));
        });
    }
    pub fn inspect(&mut self) -> Result<(), Error> {
        self.ready()?;
        let target = self.target;
        let operation = {
            let _runtime = self.runtime.enter();
            self.client
                .spawn(OperationOptions::default(), move |client, options| {
                    let result = client.inspect(target, options)?;
                    Ok(Outcome::Message(format!(
                        "Selected {} at {}",
                        result.version,
                        result.executable.display()
                    )))
                })?
        };
        self.observe(operation);
        Ok(())
    }
    pub fn plan_update(&mut self, requirements: Requirements) -> Result<(), Error> {
        self.ready()?;
        let target = self.target;
        let operation = {
            let _runtime = self.runtime.enter();
            self.client.spawn(
                OperationOptions {
                    requirements,
                    ..Default::default()
                },
                move |client, options| {
                    Ok(Outcome::UpdatePlan(Box::new(
                        client.prepare_update(target, options)?,
                    )))
                },
            )?
        };
        self.observe(operation);
        Ok(())
    }
    pub fn confirm_update(&mut self) -> Result<(), Error> {
        self.ready()?;
        let plan = self
            .update
            .take()
            .ok_or_else(|| Error::Message("Prepare an update first".into()))?;
        let sender = self.sender.clone();
        let operation = {
            let _runtime = self.runtime.enter();
            plan.spawn(ExecutionOptions::default(), move |phase| {
                let _ = sender.send(Event::Progress(format!("{phase:?}")));
            })?
        };
        self.state = State::Busy;
        self.install = None;
        self.progress.clear();
        self.message = "Updating…".into();
        self.active = Some(operation.cancellation());
        let sender = self.sender.clone();
        self.runtime.spawn(async move {
            let result = operation.wait().await.map(|updated| {
                Outcome::Message(format!(
                    "Updated to {}\nExecutable: {}\nVersion requirements satisfied: {}",
                    updated.after.installation.version,
                    updated.after.installation.executable.display(),
                    updated.after.satisfies_requirements()
                ))
            });
            let _ = sender.send(Event::Finished(result));
        });
        Ok(())
    }
    pub fn plan_install(&mut self, requirements: Requirements) -> Result<(), Error> {
        self.ready()?;
        let target = self.target;
        let operation = {
            let _runtime = self.runtime.enter();
            self.client.spawn(
                OperationOptions {
                    requirements,
                    ..Default::default()
                },
                move |client, options| {
                    Ok(Outcome::InstallPlan(
                        client.plan_install(target, options)?,
                        options.requirements.clone(),
                    ))
                },
            )?
        };
        self.observe(operation);
        Ok(())
    }
    pub fn confirm_install(&mut self) -> Result<(), Error> {
        self.ready()?;
        let requirements = self
            .install
            .take()
            .ok_or_else(|| Error::Message("Prepare an installation first".into()))?;
        let target = self.target;
        let sender = self.sender.clone();
        let operation = {
            let _runtime = self.runtime.enter();
            self.client.spawn(
                OperationOptions {
                    requirements,
                    ..Default::default()
                },
                move |client, options| {
                    let result = client.install(target, options, move |phase| {
                        let _ = sender.send(Event::Progress(format!("{phase:?}")));
                    })?;
                    Ok(Outcome::Message(format!(
                        "Installed/verified {}; requirements satisfied: {}; authentication: {:?}",
                        result.after.installation.version,
                        result.after.satisfies_requirements(),
                        result.authentication
                    )))
                },
            )?
        };
        self.observe(operation);
        Ok(())
    }
    pub fn cancel(&self) {
        if let Some(active) = &self.active {
            active.cancel();
        }
    }
    /// A window-close request is idempotent. Closing still permits polling and repainting.
    pub fn request_close(&mut self, budget: Duration) {
        if matches!(self.state, State::Closing | State::Closed) {
            return;
        }
        self.state = State::Closing;
        self.update = None;
        self.install = None;
        self.message = "Closing: waiting for confirmed cleanup…".into();
        let completion = self.client.shutdown(Instant::now() + budget);
        let sender = self.sender.clone();
        self.runtime.spawn(async move {
            let _ = sender.send(Event::Closed(completion.await));
        });
    }
    /// Drain every result on the UI thread; a late worker result never reopens admission.
    pub fn poll(&mut self) {
        while let Ok(event) = self.receiver.try_recv() {
            match event {
                Event::Progress(phase) => {
                    if self.progress.len() < 100 {
                        self.progress.push(phase);
                    }
                }
                Event::Finished(result) => {
                    self.active = None;
                    if self.state != State::Busy {
                        continue;
                    }
                    self.state = State::Idle;
                    match result {
                        Ok(Outcome::Message(message)) => self.message = message,
                        Ok(Outcome::UpdatePlan(plan)) => {
                            self.message = update_summary(&plan);
                            self.update = Some(*plan);
                        }
                        Ok(Outcome::InstallPlan(plan, requirements)) => {
                            self.message = format!(
                                "Installation plan: {plan:#?}\nRequirements: {requirements:?}"
                            );
                            if matches!(
                                plan.action,
                                CliInstallAction::Ready | CliInstallAction::Install
                            ) {
                                self.install = Some(requirements);
                            }
                        }
                        Err(error) => {
                            // Read sticky cleanup evidence independently of pending work.
                            if self.client.status().unconfirmed {
                                self.client.request_shutdown();
                                self.state = State::CloseFailed;
                                self.message = format!(
                                    "Cleanup is not confirmed: {error}. Keep the application open and wait again."
                                );
                            } else {
                                self.message = format!(
                                    "Operation failed: {error}\n{:?}\nInspect and prepare a new plan before retrying.",
                                    error.response()
                                );
                            }
                        }
                    }
                }
                Event::Closed(Ok(())) => {
                    self.state = State::Closed;
                    self.message = "Cleanup confirmed".into();
                }
                Event::Closed(Err(error)) => {
                    self.state = State::CloseFailed;
                    self.message = format!(
                        "Cleanup is not confirmed: {error}. Keep the application open and wait again."
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_cli_maintenance::{HostEnv, providers, shutdown::ShutdownError};

    #[test]
    fn an_uncertain_operation_result_closes_admission_before_the_next_click() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let client = MaintenanceClient::new(HostEnv::default());
        let operation = {
            let _enter = runtime.enter();
            client
                .spawn(OperationOptions::default(), |_, _| {
                    Err(Error::Shutdown(ShutdownError::Unconfirmed))
                })
                .unwrap()
        };
        let mut ui = Controller::new(client, runtime.handle().clone(), providers::CODEX);
        ui.observe(operation);
        let deadline = Instant::now() + Duration::from_secs(2);
        while ui.state() == State::Busy {
            ui.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(ui.state(), State::CloseFailed);
        assert!(ui.message.contains("not confirmed"));
        assert!(ui.inspect().is_err());
        assert!(ui.confirm_install().is_err());
    }
}
