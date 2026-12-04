//! The desktop application of Chronophone (ADR 0024): one native window, no browser, no HTTP.
//! The projects are read and written in-process through `chronophone-studio`, the steps run on
//! its job queue, and the preview is drawn by the engine itself.
//!
//! Layout of the web UI it replaces: the project list on the left, the open project in the
//! middle, the jobs at the bottom.

mod assistant;
mod audio;
mod conversation;
mod draft;
mod format;
mod forms;
mod home;
mod icons;
mod jobs;
mod markdown;
mod moods;
mod pictures;
mod preview;
mod project;
mod services;
mod settings;
mod steps;
mod theme;
mod toast;
mod visual;

use chronophone_core::status::ProjectSummary;
use chronophone_protocol::{DoctorReport, JobInfo, LogLine};
use eframe::egui;
use services::{Event, Services, Slot};
use std::collections::VecDeque;
use std::path::PathBuf;
use tokio_util::sync::CancellationToken;

/// Log lines kept by the window.
const KEEP_LOGS: usize = 2000;

/// What `chronophone app` opens.
#[derive(Debug, Clone)]
pub struct Options {
    /// The projects folder.
    pub root: PathBuf,
    /// A project to open at once.
    pub project: Option<String>,
    /// Closes the window when cancelled (Ctrl+C in the terminal).
    pub stop: CancellationToken,
}

/// Opens the window and returns when it is closed. Runs on the calling thread, which must be
/// the main one (the windowing systems want it), inside the multi-thread Tokio `runtime` the
/// background work runs on.
pub fn run(opts: Options, runtime: tokio::runtime::Handle) -> Result<(), String> {
    let _entered = runtime.enter();
    let services = Services::start(opts.root.clone(), runtime.clone());
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Chronophone")
            .with_app_id("chronophone")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Chronophone",
        native,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            services.waker.set(&cc.egui_ctx);
            let (ctx, stop) = (cc.egui_ctx.clone(), opts.stop.clone());
            runtime.spawn(async move {
                stop.cancelled().await;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                ctx.request_repaint();
            });
            Ok(Box::new(App::new(services, opts.project)))
        }),
    )
    .map_err(|e| e.to_string())
}

/// Where the window is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// The project list and the machine.
    Home,
    /// A project, at one of its steps.
    Project(String, project::Tab),
}

/// The whole window.
pub struct App {
    services: Services,
    route: Route,
    projects: Option<Vec<ProjectSummary>>,
    projects_slot: Slot<Vec<ProjectSummary>>,
    projects_stale: bool,
    doctor: Option<DoctorReport>,
    doctor_slot: Slot<DoctorReport>,
    checking: bool,
    jobs: Vec<JobInfo>,
    logs: VecDeque<LogLine>,
    toasts: toast::Toasts,
    new_project: home::NewProject,
    view: Option<project::ProjectView>,
    audio: audio::Audio,
    pictures: pictures::Pictures,
    dock: jobs::Dock,
    /// A request for the assistant of a project not open yet.
    ask: Option<jobs::Ask>,
}

impl App {
    fn new(services: Services, open: Option<String>) -> Self {
        let mut app = Self {
            services,
            route: open.map_or(Route::Home, |p| Route::Project(p, project::Tab::Ecrire)),
            projects: None,
            projects_slot: Slot::default(),
            projects_stale: true,
            doctor: None,
            doctor_slot: Slot::default(),
            checking: false,
            jobs: Vec::new(),
            logs: VecDeque::new(),
            toasts: toast::Toasts::default(),
            new_project: home::NewProject::default(),
            view: None,
            audio: audio::Audio::default(),
            pictures: pictures::Pictures::default(),
            dock: jobs::Dock::default(),
            ask: None,
        };
        app.diagnose();
        app
    }

    /// Runs the machine's diagnosis in the background.
    fn diagnose(&mut self) {
        if self.checking {
            return;
        }
        self.checking = true;
        let slot = self.doctor_slot.clone();
        self.services.blocking(chronophone_render::doctor::diagnose, move |r| slot.put(r));
    }

    fn reload_projects(&mut self) {
        self.projects_stale = false;
        let (root, slot) = (self.services.root.clone(), self.projects_slot.clone());
        self.services.blocking(move || chronophone_core::status::list_projects(Some(&root)), move |p| slot.put(p));
    }

    /// Opens `route`.
    pub fn open(&mut self, route: Route) {
        self.route = route;
    }

    fn take_background(&mut self) {
        if let Some(p) = self.projects_slot.take() {
            self.projects = Some(p);
        }
        if let Some(d) = self.doctor_slot.take() {
            self.doctor = Some(d);
            self.checking = false;
        }
        for event in self.services.drain() {
            match event {
                Event::Job(job) => {
                    if let Some(view) = &mut self.view {
                        view.on_job(&job);
                    }
                    match self.jobs.iter_mut().find(|j| j.id == job.id) {
                        Some(j) => *j = *job,
                        None => self.jobs.push(*job),
                    }
                }
                Event::Log(line) => {
                    self.logs.push_back(line);
                    while self.logs.len() > KEEP_LOGS {
                        self.logs.pop_front();
                    }
                }
                Event::Project(name) => {
                    self.projects_stale = true;
                    if let Some(view) = &mut self.view
                        && view.name() == name
                    {
                        view.stale();
                    }
                }
            }
        }
        if self.projects_stale {
            self.reload_projects();
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.take_background();
        if let Some(e) = self.audio.poll() {
            self.toasts.notify(e, true);
        }
        if ctx.input(|i| i.viewport().close_requested())
            && let Some(view) = &mut self.view
        {
            view.save_now(&self.services);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        home::sidebar(self, ui);
        if let Some(ask) = jobs::dock(&mut self.dock, ui, &self.services, &self.jobs, &self.logs) {
            let tab = match &self.route {
                Route::Project(name, tab) if *name == ask.0 => *tab,
                _ => project::Tab::Ecrire,
            };
            self.route = Route::Project(ask.0.clone(), tab);
            self.ask = Some(ask);
        }
        egui::CentralPanel::default().show(ui, |ui| match self.route.clone() {
            Route::Home => home::home(self, ui),
            Route::Project(name, tab) => {
                if self.view.as_ref().is_none_or(|v| v.name() != name) {
                    self.view = Some(project::ProjectView::open(&self.services, &name));
                }
                if let Some(view) = &mut self.view {
                    if let Some((_, prompt, display)) = self.ask.take_if(|a| a.0 == name) {
                        view.ask(prompt, Some(display), None);
                    }
                    let mut shell = project::Shell {
                        services: &self.services,
                        toasts: &mut self.toasts,
                        jobs: &self.jobs,
                        audio: &mut self.audio,
                        pictures: &mut self.pictures,
                    };
                    if let Some(route) = view.ui(ui, tab, &mut shell) {
                        self.route = route;
                    }
                }
            }
        });
        self.toasts.ui(ui);
    }
}

#[cfg(test)]
mod tests;
