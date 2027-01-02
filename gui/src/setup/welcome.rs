//! First launch shares the normal open and sample actions, including their failure paths.
use super::*;
use crate::app::actions::ActionId;
use patiocnc_core::i18n;

#[derive(Default, PartialEq)]
pub(super) enum Entry {
    #[default]
    Assistant,
    Welcome,
    FromWelcome,
}

impl Wizard {
    pub fn welcome(&mut self, fresh: bool) {
        self.start(fresh);
        self.entry = Entry::Welcome;
    }

    /// The assistant is being filled in. The welcome gives way to a project that is opened.
    #[cfg(any(target_os = "macos", test))]
    pub fn busy(&self) -> bool {
        self.open && self.entry != Entry::Welcome
    }
}
impl App {
    /// A successful open, sample or explicit blank start suppresses the next welcome, also after this one was closed. Returns whether
    /// this was the first start and could be stored: a failure to store it is in the message bar, which should then stay as it is.
    pub fn complete_welcome(&mut self) -> bool {
        if self.ui.setup.entry != Entry::Welcome {
            return false;
        }
        self.ui.setup.open = false;
        self.ui.setup.entry = Entry::Assistant;
        self.remember_start()
    }
}
impl Wizard {
    pub(super) fn cancel(&mut self) {
        if self.entry == Entry::FromWelcome {
            self.welcome(self.first);
        } else {
            self.open = false;
        }
    }
}

/// Returns the language that was picked.
fn language(ui: &mut egui::Ui) -> Option<&'static str> {
    let now = i18n::language();
    let mut selected = now;
    ui.horizontal(|ui| {
        ui.label(tr("Language"));
        let name = i18n::LANGUAGES
            .iter()
            .find(|(code, _, _)| *code == now)
            .map_or(now, |(_, name, _)| *name);
        egui::ComboBox::from_id_salt("welcome_language")
            .selected_text(name)
            .show_ui(ui, |ui| {
                for &(code, name, _) in i18n::LANGUAGES {
                    ui.selectable_value(&mut selected, code, name);
                }
            });
    });
    (selected != now).then_some(selected)
}

pub(super) enum Choice {
    Action(ActionId),
    Configure,
    Blank,
    /// Whether to stay away from the next start on.
    Hide(bool),
    Language(&'static str),
}

/// Leave dispatch to the setup window so rendering cannot change the active document.
pub(super) fn show(ui: &mut egui::Ui, mut hide: bool) -> Option<Choice> {
    let mut choice = language(ui).map(Choice::Language);
    ui.add_space(16.0);
    title(ui, tr("Welcome to PatioCNC"));
    ui.add_space(8.0);
    sub(
        ui,
        tr("Preview an engraved name plate in 3D. No machine needed."),
    );
    ui.add_space(12.0);
    let size = egui::vec2(ui.available_width(), 40.0);
    let sample = crate::theme::components::primary(ui, tr("Explore a sample")).min_size(size);
    if ui.add(sample).clicked() {
        choice = Some(Choice::Action(ActionId::SampleNamePlate));
    }
    ui.add_space(6.0);
    sub(
        ui,
        tr("Before cutting, check your machine, stock, zero, tools and feeds."),
    );
    ui.add_space(18.0);
    if ui
        .add(egui::Button::new(tr("Set up my CNC machine")).min_size(size))
        .clicked()
    {
        choice = Some(Choice::Configure);
    }
    ui.add_space(6.0);
    if ui
        .add(egui::Button::new(tr("Open project…")).min_size(size))
        .clicked()
    {
        choice = Some(Choice::Action(ActionId::Open));
    }
    ui.add_space(14.0);
    if ui.link(tr("Start with a blank project")).clicked() {
        choice = Some(Choice::Blank);
    }
    ui.add_space(6.0);
    ui.weak(format!(
        "{} → {}  ·  {}",
        tr("Help"),
        tr("Setup assistant"),
        tr("Quick tour")
    ));
    ui.add_space(6.0);
    if crate::widgets::check(ui, &mut hide, tr("Do not show again")).changed() {
        choice = Some(Choice::Hide(hide));
    }
    choice
}

pub(super) fn picture(ui: &mut egui::Ui, rect: egui::Rect) {
    let id = egui::Id::unique("welcome_plate");
    let texture = ui
        .ctx()
        .data(|d| d.get_temp::<egui::TextureHandle>(id))
        .or_else(|| {
            let t = crate::about::png_texture(
                ui.ctx(),
                "name_plate",
                include_bytes!("../../../assets/brand/name-plate.png"),
            )?;
            ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
            Some(t)
        });
    if let Some(t) = texture {
        let size = t.resolution_vec2() * (rect.width() / t.resolution_vec2().x);
        egui::Image::new(&t)
            .corner_radius(crate::theme::radius::M)
            .paint_at(ui, egui::Rect::from_center_size(rect.center(), size));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The session writes its own copy of the settings over the file when something in it changes: a start and a language that were
    /// only in the file were lost with that, and the welcome came back at every start.
    #[test]
    fn the_start_and_the_language_outlast_the_next_change_of_a_setting() {
        let mut app = App::new(None);
        app.ui.setup.welcome(true);
        // English, as the language is that of every test in the process
        assert_eq!(app.ui.prefs.language, None);
        app.choose_language("en");
        app.request(crate::app::Action::Sample(
            patiocnc_core::sample::Kind::NamePlate,
        ));
        app.canvas.snap.grid_on = !app.canvas.snap.grid_on;
        app.sync_prefs(&egui::Context::default());
        let stored = crate::prefs::load();
        assert_eq!(stored.grid_on, Some(app.canvas.snap.grid_on));
        assert_eq!(stored.setup_done, Some(true));
        assert_eq!(stored.language.as_deref(), Some("en"));
    }

    #[test]
    fn closing_is_temporary_and_cancel_returns_to_welcome() {
        let mut w = Wizard::default();
        w.welcome(false);
        w.entry = Entry::FromWelcome;
        w.cancel();
        assert!(w.open && !w.first && w.entry == Entry::Welcome);
        w.cancel();
        assert!(!w.open);
        assert_ne!(crate::prefs::load().setup_done, Some(true));
    }

    #[test]
    fn it_can_be_told_to_stay_away_and_to_come_back() {
        let mut app = App::new(None);
        app.ui.setup.welcome(true);
        app.hide_welcome(true);
        app.ui.setup.cancel();
        assert_eq!(crate::prefs::load().setup_done, Some(true));
        app.hide_welcome(false);
        assert_ne!(crate::prefs::load().setup_done, Some(true));
    }

    /// Closing the welcome is for this session only, but a project opened after that is a start.
    #[test]
    fn a_sample_opened_after_closing_counts_too() {
        let mut app = App::new(None);
        app.ui.setup.welcome(true);
        app.ui.setup.cancel();
        assert_ne!(crate::prefs::load().setup_done, Some(true));
        app.request(crate::app::Action::Sample(
            patiocnc_core::sample::Kind::NamePlate,
        ));
        assert_eq!(crate::prefs::load().setup_done, Some(true));
    }

    /// The first sample says what it shows and offers the tour; one opened later does not, and the offer goes with its message.
    #[test]
    fn the_first_sample_offers_the_tour() {
        let mut app = App::new(None);
        let sample = crate::app::Action::Sample(patiocnc_core::sample::Kind::NamePlate);
        app.ui.setup.welcome(true);
        app.request(sample.clone());
        assert!(app.ui.tour.is_offered(app.ui.error.as_deref()));
        assert!(!app.ui.tour.is_offered(Some("another message")));
        app.doc.clear_dirty();
        app.ui.error = None;
        app.request(sample);
        assert!(!app.ui.tour.is_offered(app.ui.error.as_deref()));
    }

    /// The offer names no sample in particular: any of them can be the first.
    #[test]
    fn another_sample_offers_the_tour_with_the_same_words() {
        let offer = |kind| {
            let mut app = App::new(None);
            app.ui.setup.welcome(true);
            app.request(crate::app::Action::Sample(kind));
            assert!(app.ui.tour.is_offered(app.ui.error.as_deref()));
            app.ui.error.clone().unwrap()
        };
        let text = offer(patiocnc_core::sample::Kind::Box);
        assert_eq!(text, offer(patiocnc_core::sample::Kind::NamePlate));
        assert!(!text.contains("name plate"), "{text}");
    }

    /// The message that the start could not be stored is not covered by the offer.
    #[test]
    fn a_start_that_cannot_be_stored_says_so_and_offers_nothing() {
        let mut app = App::new(None);
        app.ui.setup.welcome(true);
        // a file in the place of this test's own config folder: nothing can be written in it
        let config = crate::toolmgr::config_dir().unwrap();
        let _ = std::fs::remove_dir_all(&config);
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(&config, "in the way").unwrap();
        app.request(crate::app::Action::Sample(
            patiocnc_core::sample::Kind::NamePlate,
        ));
        let said = app.ui.error.clone().unwrap_or_default();
        assert!(said.contains("Save failed"), "{said}");
        assert!(!app.ui.tour.is_offered(Some(&said)));
        assert!(!app.ui.setup.open);
    }

    #[test]
    fn failed_open_can_be_retried_and_success_dismisses_welcome() {
        let mut app = App::new(None);
        app.ui.setup.welcome(true);
        let path = crate::toolmgr::config_dir().unwrap().join("example.patio");
        app.open(path.to_str().unwrap());
        assert!(app.ui.setup.open);
        assert_ne!(crate::prefs::load().setup_done, Some(true));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, patiocnc_core::save_project(app.doc.file()).unwrap()).unwrap();
        app.open(path.to_str().unwrap());
        assert!(!app.ui.setup.open);
        assert_eq!(crate::prefs::load().setup_done, Some(true));
    }

    #[test]
    fn sample_is_unsaved_and_counts_as_a_successful_start() {
        let mut app = App::new(None);
        app.ui.setup.welcome(true);
        app.request(crate::app::Action::Sample(
            patiocnc_core::sample::Kind::NamePlate,
        ));
        assert!(app.doc.dirty() && app.doc.path().is_empty());
        assert!(!app.ui.setup.open);
        assert_eq!(crate::prefs::load().setup_done, Some(true));
    }
}
