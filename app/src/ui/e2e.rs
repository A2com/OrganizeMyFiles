//! Tests d'enchaînement de bout en bout (sans fenêtre) : ce que fait un utilisateur, de l'ajout
//! d'un dossier à l'annulation, puis fermeture et relance de l'appli.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::*;

fn blank_app() -> App {
    let mut app = App::blank(Launch {
        bg_time: 0.0,
        screenshot: None,
        tab: None,
        empty: false,
        background: false,
        show_intro: false,
        intro_time: None,
    });
    app.notify = false; // pas de vraie notification pendant les tests
    app
}

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("organizemyfiles-e2e-{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

/// Ajoute un dossier suivi et une règle « extension png → déplacer vers `dest` » ; renvoie l'id de la règle.
fn add_png_rule(app: &mut App, watched: &Path, dest: &Path) -> u64 {
    app.add_folders(vec![watched.to_path_buf()]);
    let folder_id = app.folders[0].id;
    app.new_rule_in(folder_id);
    let rule = app.rules.last_mut().expect("la règle a été créée");
    rule.name = "Images".into();
    rule.conditions = vec![Condition { field: Field::Extension, op: Op::Equals, value: "png".into() }];
    let mut action = Action::new(ActionKind::Move);
    action.params.insert("destination".into(), dest.to_string_lossy().into_owned());
    rule.actions = vec![action];
    rule.id
}

#[test]
fn full_journey_add_folder_rule_organise_undo_restart() {
    let (watched, dest) = (temp_dir("in"), temp_dir("out"));
    let mut app = blank_app();

    // 1. Dossier + règle.
    add_png_rule(&mut app, &watched, &dest);
    assert_eq!(app.folders.len(), 1);
    assert_eq!(app.rules.len(), 1);

    // 2. Deux fichiers déposés, un seul correspond à la règle.
    std::fs::write(watched.join("photo.png"), b"png").unwrap();
    std::fs::write(watched.join("notes.txt"), b"txt").unwrap();

    // 3. « Organiser » : seul le .png bouge ; l'historique le dit.
    app.run_batch(false);
    assert!(dest.join("photo.png").exists());
    assert!(watched.join("notes.txt").exists());
    assert!(!watched.join("photo.png").exists());
    assert_eq!(app.history.len(), 1);
    assert_eq!(app.history[0].status, Status::Applied);

    // 4. Annuler : le fichier revient, l'entrée passe à « Annulé ».
    app.undo(0);
    assert!(watched.join("photo.png").exists());
    assert!(!dest.join("photo.png").exists());
    assert_eq!(app.history[0].status, Status::Undone);

    // 5. Fermeture puis relance : tout est retrouvé.
    let saved = store::to_json(&app.snapshot());
    let state: State = serde_json::from_str(&saved).expect("l'état sauvegardé se relit");
    let mut relaunched = blank_app();
    relaunched.restore(state);
    assert_eq!(relaunched.folders.len(), 1);
    assert_eq!(relaunched.rules.len(), 1);
    assert_eq!(relaunched.history.len(), 1);
    assert_eq!(relaunched.history[0].status, Status::Undone);
    assert_eq!(relaunched.rules[0].name, "Images");
}

#[test]
fn preview_never_touches_files() {
    let (watched, dest) = (temp_dir("pin"), temp_dir("pout"));
    let mut app = blank_app();
    add_png_rule(&mut app, &watched, &dest);
    std::fs::write(watched.join("photo.png"), b"png").unwrap();
    app.run_batch(true);
    assert!(watched.join("photo.png").exists(), "l'aperçu ne déplace rien");
    assert!(!dest.join("photo.png").exists());
    assert_eq!(app.history.len(), 1);
    assert_eq!(app.history[0].status, Status::DryRun);
}

#[test]
fn removing_a_folder_can_be_undone_with_its_rules() {
    let (watched, dest) = (temp_dir("rin"), temp_dir("rout"));
    let mut app = blank_app();
    add_png_rule(&mut app, &watched, &dest);
    app.remove_folder(0);
    assert!(app.folders.is_empty() && app.rules.is_empty());
    app.restore_folder();
    assert_eq!(app.folders.len(), 1);
    assert_eq!(app.rules.len(), 1);
}

#[test]
fn cmd_comma_opens_settings_and_plain_comma_does_nothing() {
    let mut app = blank_app();
    app.tab = Tab::Dashboard;
    let ctx = egui::Context::default();
    let key = |modifiers| egui::Event::Key { key: egui::Key::Comma, physical_key: None, pressed: true, repeat: false, modifiers };

    // ⌘, : le raccourci macOS standard ouvre les réglages.
    ctx.begin_pass(egui::RawInput { events: vec![key(egui::Modifiers::COMMAND)], ..Default::default() });
    app.global_shortcuts(&ctx);
    let _ = ctx.end_pass();
    assert!(matches!(app.tab, Tab::Settings), "⌘, ouvre les réglages");

    // Virgule seule : aucun changement d'onglet.
    app.tab = Tab::Dashboard;
    ctx.begin_pass(egui::RawInput { events: vec![key(egui::Modifiers::NONE)], ..Default::default() });
    app.global_shortcuts(&ctx);
    let _ = ctx.end_pass();
    assert!(matches!(app.tab, Tab::Dashboard), "virgule seule ne change rien");
}

#[test]
fn intro_shows_until_it_has_been_seen_and_never_when_launched_in_background() {
    let mut seen = blank_app();
    let mut state = seen.snapshot();
    state.settings.intro_seen = true;
    seen.restore(state);
    assert!(seen.intro.is_none(), "déjà vue : pas d'introduction");

    let mut first = blank_app();
    let mut state = first.snapshot();
    state.settings.intro_seen = false;
    first.restore(state);
    assert!(first.intro.is_some(), "pas encore vue : on la montre");
    assert!(!first.intro_seen);

    // Démarrage à l'ouverture de session : jamais d'introduction.
    let mut background = App::blank(Launch {
        bg_time: 0.0,
        screenshot: None,
        tab: None,
        empty: false,
        background: true,
        show_intro: false,
        intro_time: None,
    });
    let mut state = background.snapshot();
    state.settings.intro_seen = false;
    background.restore(state);
    assert!(background.intro.is_none());
}

/// Dessine l'écran Règles une fois, sans fenêtre : sert à vérifier qu'aucune étape ne plante.
fn draw_rules(app: &mut App, ctx: &egui::Context) {
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| app.rules_ui(ui));
    });
}

/// Cherche un texte dans une forme, y compris dans les groupes de formes.
fn forme_contient(shape: &egui::Shape, motif: &str) -> bool {
    match shape {
        egui::Shape::Text(t) => t.galley.text().contains(motif),
        egui::Shape::Vec(v) => v.iter().any(|s| forme_contient(s, motif)),
        _ => false,
    }
}

/// Ordonnées des textes `motif` d'une forme, y compris dans les groupes de formes.
fn positions_texte(shape: &egui::Shape, motif: &str, ys: &mut Vec<f32>) {
    match shape {
        egui::Shape::Text(t) if t.galley.text().contains(motif) => ys.push(t.pos.y),
        egui::Shape::Vec(v) => v.iter().for_each(|s| positions_texte(s, motif, ys)),
        _ => {}
    }
}

/// Dessine l'Aperçu entier (barre latérale + contenu) sans fenêtre, aux deux tailles de la
/// fenêtre : rien ne panique, le bouton « Organiser maintenant » est peint dans la carte, à droite
/// de l'anneau « Dernier lot », et dessiner ne touche ni l'historique ni les fichiers.
#[test]
fn apercu_bouton_se_dessine() {
    let (watched, dest) = (temp_dir("draw-in"), temp_dir("draw-out"));
    let mut app = blank_app();
    add_png_rule(&mut app, &watched, &dest);
    std::fs::write(watched.join("photo.png"), b"png").unwrap();
    app.run_batch(false);
    assert_eq!(app.history.len(), 1);
    assert_eq!(app.history[0].status, Status::Applied);

    let ctx = egui::Context::default();
    load_fonts(&ctx);
    apply_theme(&ctx);

    for taille in [egui::vec2(1180.0, 780.0), egui::vec2(980.0, 640.0)] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, taille);
        let raw = || egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        fn dessiner_apercu(app: &mut App, ctx: &egui::Context) {
            egui::TopBottomPanel::top("topbar").exact_height(TOPBAR_H).show(ctx, |ui| app.top_bar(ui));
            egui::SidePanel::left("sidebar").exact_width(SIDEBAR_W).show(ctx, |ui| app.sidebar(ui));
            egui::CentralPanel::default().show(ctx, |ui| app.dashboard(ui));
        }
        // Deux images : les textures et les animations se posent à la deuxième.
        let _ = ctx.run(raw(), |ctx| dessiner_apercu(&mut app, ctx));
        let sortie = ctx.run(raw(), |ctx| dessiner_apercu(&mut app, ctx));
        // Le bouton « Organiser » n'est peint que dans la carte, plus dans la barre du haut.
        let mut organise = Vec::new();
        for s in &sortie.shapes {
            positions_texte(&s.shape, "Organiser", &mut organise);
        }
        assert!(!organise.is_empty(), "le bouton « Organiser » est peint dans la carte à {taille:?}");
        assert!(
            organise.iter().all(|y| *y > TOPBAR_H + MENU_BAND_H),
            "aucun « Organiser » dans la barre du haut à {taille:?} : {organise:?}"
        );
        // Le titre « MENU » est revenu au-dessus de « Aperçu ».
        assert!(
            sortie.shapes.iter().any(|s| forme_contient(&s.shape, "MENU")),
            "le titre « MENU » est peint dans la barre latérale à {taille:?}"
        );

        // Géométrie : le bouton et l'anneau sont dans la carte, disjoints, bouton à droite.
        let hero = egui::Rect::from_min_size(
            egui::Pos2::new(screen.left() + SIDEBAR_W, screen.top() + TOPBAR_H),
            egui::vec2(taille.x - SIDEBAR_W, 214.0),
        );
        let bouton = bouton_carte_rect(hero);
        let anneau = anneau_carte_centre(hero, true);
        assert!(hero.contains_rect(bouton), "le bouton est dans la carte à {taille:?}");
        assert!(bouton.left() > anneau.x + 55.0, "le bouton est à droite de l'anneau à {taille:?}");
        assert!(bouton.left() - (anneau.x + 55.0) >= 31.5, "l'écart anneau → bouton reste vide à {taille:?}");
        assert!(bouton.bottom() <= hero.bottom(), "le bouton ne déborde pas de la carte à {taille:?}");
    }

    // Dessiner n'a rien déplacé ni ajouté à l'historique.
    assert_eq!(app.history.len(), 1, "aucune entrée ajoutée par le dessin");
    assert_eq!(app.history[0].status, Status::Applied);
    assert!(dest.join("photo.png").exists());
}

/// Rectangles des textes contenant `motif`, y compris dans les groupes de formes.
fn rectangles_texte(shape: &egui::Shape, motif: &str, out: &mut Vec<egui::Rect>) {
    match shape {
        egui::Shape::Text(t) if t.galley.text().contains(motif) => {
            out.push(egui::Rect::from_min_size(t.pos, t.galley.size()));
        }
        egui::Shape::Vec(v) => v.iter().for_each(|s| rectangles_texte(s, motif, out)),
        _ => {}
    }
}

/// Rectangles des onglets de règles peints (« Règle N : nom »), pas du nom dans l'éditeur.
fn rectangles_onglet(shape: &egui::Shape, out: &mut Vec<egui::Rect>) {
    match shape {
        egui::Shape::Text(t) if t.galley.text().starts_with("Règle ") && t.galley.text().contains(" : ") => {
            out.push(egui::Rect::from_min_size(t.pos, t.galley.size()));
        }
        egui::Shape::Vec(v) => v.iter().for_each(|s| rectangles_onglet(s, out)),
        _ => {}
    }
}

/// Dessine la page telle que `update` la compose (barre du haut, barre latérale, défilement, Règles).
fn dessiner_page(app: &mut App, ctx: &egui::Context, taille: egui::Vec2) -> egui::FullOutput {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, taille);
    let raw = || egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    fn dessiner(app: &mut App, ctx: &egui::Context) {
        egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
            egui::TopBottomPanel::top("topbar").exact_height(TOPBAR_H).show_inside(ui, |ui| app.top_bar(ui));
            egui::SidePanel::left("sidebar").resizable(false).exact_width(SIDEBAR_W).show_inside(ui, |ui| app.sidebar(ui));
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                egui::Frame::none().inner_margin(egui::Margin::symmetric(28.0, 0.0)).show(ui, |ui| {
                    ui.add_space(MENU_BAND_H);
                    app.rules_ui(ui);
                });
            });
        });
    }
    // Deux images : les textures, les largeurs animées et les barres de défilement se posent à la deuxième.
    let _ = ctx.run(raw(), |ctx| dessiner(app, ctx));
    ctx.run(raw(), |ctx| dessiner(app, ctx))
}

/// Les onglets de règles passent à la ligne et rien ne sort de la fenêtre, aux deux tailles.
#[test]
fn les_regles_avancees_tiennent_dans_la_fenetre() {
    let dir = temp_dir("rules-wrap");
    let mut app = blank_app();
    app.add_folders(vec![dir.clone()]);
    let folder_id = app.folders[0].id;
    app.rules_mode = RulesMode::Advanced;
    for i in 0..12 {
        app.new_rule_in(folder_id);
        let rule = app.rules.last_mut().expect("la règle a été créée");
        rule.name = format!("Règle de test {i} au nom assez long");
        rule.conditions = vec![Condition { field: Field::Extension, op: Op::Equals, value: "png".into() }];
    }
    app.tab = Tab::Rules;
    app.selected_rule = 0;

    let ctx = egui::Context::default();
    load_fonts(&ctx);
    apply_theme(&ctx);

    for taille in [egui::vec2(1180.0, 780.0), egui::vec2(980.0, 640.0)] {
        let sortie = dessiner_page(&mut app, &ctx, taille);

        let mut onglets = Vec::new();
        let mut textes = Vec::new();
        for s in &sortie.shapes {
            rectangles_onglet(&s.shape, &mut onglets);
            rectangles_texte(&s.shape, "", &mut textes);
        }
        assert_eq!(onglets.len(), 12, "les 12 onglets sont dessinés à {taille:?}");
        let limite = taille.x - 16.0;
        assert!(
            onglets.iter().all(|r| r.right() <= limite),
            "un onglet sort de la fenêtre à {taille:?} : {:?}",
            onglets.iter().map(|r| r.right()).filter(|x| *x > limite).collect::<Vec<_>>()
        );
        assert!(
            textes.iter().all(|r| r.right() <= limite),
            "un texte sort de la fenêtre à {taille:?} : {:?}",
            textes.iter().filter(|r| r.right() > limite).map(|r| (r.right(), r.top())).collect::<Vec<_>>()
        );
        if taille.x <= 980.0 {
            let mut lignes: Vec<i32> = onglets.iter().map(|r| r.top() as i32).collect();
            lignes.sort_unstable();
            lignes.dedup();
            assert!(lignes.len() >= 2, "les onglets devraient passer à la ligne à {taille:?}");
        }
    }

    // Dessiner n'a rien modifié.
    assert_eq!(app.rules.len(), 12);
    assert_eq!(app.selected_rule, 0);
}

#[test]
fn rules_mode_is_remembered_across_restarts() {
    let mut app = blank_app();
    assert_eq!(app.rules_mode, RulesMode::Simple, "un nouvel utilisateur démarre en simple");
    app.rules_mode = RulesMode::Advanced;
    let state = app.snapshot();
    let mut again = blank_app();
    again.restore(state);
    assert_eq!(again.rules_mode, RulesMode::Advanced);
}

#[test]
fn a_new_rule_in_simple_mode_starts_empty_and_every_step_draws() {
    let dir = temp_dir("simple-steps");
    let mut app = blank_app();
    add_png_rule(&mut app, &dir, &dir.join("out"));
    let folder_id = app.folders[0].id;
    app.new_rule_in(folder_id);
    let rule = app.rules.last().unwrap();
    assert!(rule.conditions.is_empty(), "l'assistant propose lui-même les conditions");
    assert_eq!(rule.actions.len(), 1);
    assert_eq!(rule.actions[0].param(ON_CONFLICT_PARAM_KEY), CONFLICT_NUMBER);

    let ctx = egui::Context::default();
    load_fonts(&ctx);
    apply_theme(&ctx);
    for step in 1..=3 {
        app.simple_step = step;
        draw_rules(&mut app, &ctx);
    }
    assert_eq!(app.rules.last().unwrap().conditions.len(), 0, "dessiner ne modifie jamais la règle");
}

#[test]
fn the_simple_mode_starts_on_the_home_and_a_new_rule_opens_the_wizard() {
    let dir = temp_dir("simple-home");
    let mut app = blank_app();
    assert_eq!(app.simple_view, SimpleView::Home, "l'écran Règles s'ouvre sur l'accueil");
    let rid = add_png_rule(&mut app, &dir, &dir.join("out"));
    assert_eq!(app.simple_view, SimpleView::Wizard, "ajouter une règle ouvre l'assistant");

    let ctx = egui::Context::default();
    load_fonts(&ctx);
    apply_theme(&ctx);
    app.simple_view = SimpleView::Home;
    draw_rules(&mut app, &ctx);
    app.simple_view = SimpleView::Done(rid);
    draw_rules(&mut app, &ctx);
    assert_eq!(app.simple_view, SimpleView::Done(rid), "la confirmation reste affichée tant qu'on ne clique pas");

    app.rules.clear();
    draw_rules(&mut app, &ctx);
    assert_eq!(app.simple_view, SimpleView::Home, "règle disparue : retour à l'accueil");
}

#[test]
fn an_advanced_rule_is_left_untouched_in_simple_mode() {
    let dir = temp_dir("simple-advanced-rule");
    let mut app = blank_app();
    add_png_rule(&mut app, &dir, &dir.join("out"));
    app.rules[0].recursion_depth = 2;
    app.rules[0].match_all = false;
    let before = format!("{:?}", app.rules[0]);

    let ctx = egui::Context::default();
    load_fonts(&ctx);
    apply_theme(&ctx);
    app.rules_mode = RulesMode::Simple;
    draw_rules(&mut app, &ctx);
    assert_eq!(format!("{:?}", app.rules[0]), before, "la règle n'est pas modifiée en silence");
    assert_eq!(app.rules_mode, RulesMode::Simple);

    app.rules_mode = RulesMode::Advanced;
    draw_rules(&mut app, &ctx);
    assert_eq!(format!("{:?}", app.rules[0]), before);
}

fn release(version: &str) -> update::Release {
    update::Release { version: version.into(), page_url: "https://example.org".into(), notes: String::new(), dmg_url: None, sha256: None }
}

#[test]
fn update_answers_drive_the_state_and_the_banner_draws() {
    let mut app = blank_app();
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    apply_theme(&ctx);
    let (tx, rx) = std::sync::mpsc::channel();
    app.update_rx = Some(rx);

    // Vérification automatique sans réseau : silence.
    tx.send(update::Msg::Checked { manual: false, result: Err("réseau".into()) }).unwrap();
    app.poll_update();
    assert_eq!(app.update, update::State::Idle);

    // Vérification manuelle sans réseau : l'erreur est dite.
    tx.send(update::Msg::Checked { manual: true, result: Err("réseau".into()) }).unwrap();
    app.poll_update();
    assert_eq!(app.update, update::State::Failed("réseau".into()));

    // Nouvelle version : le bandeau se dessine sur tous les écrans ; « Plus tard » ne remet rien en cause.
    tx.send(update::Msg::Checked { manual: false, result: Ok(Some(release("9.9.9"))) }).unwrap();
    app.poll_update();
    assert!(matches!(app.update, update::State::Available(_)));
    for tab in [Tab::Dashboard, Tab::Rules, Tab::Settings] {
        app.tab = tab;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.notices(ui);
                if tab == Tab::Settings {
                    app.settings_ui(ui);
                }
            });
        });
    }

    // Déjà à jour.
    tx.send(update::Msg::Checked { manual: true, result: Ok(None) }).unwrap();
    app.poll_update();
    assert_eq!(app.update, update::State::UpToDate);
}

#[test]
fn update_check_setting_is_remembered() {
    let mut app = blank_app();
    assert!(app.check_updates);
    app.check_updates = false;
    let state = app.snapshot();
    let mut again = blank_app();
    again.restore(state);
    assert!(!again.check_updates);
}

#[test]
fn the_folder_panel_opens_selects_and_keeps_at_least_one_folder() {
    let dir = temp_dir("simple-panel");
    let (second, third) = (temp_dir("simple-panel-2"), temp_dir("simple-panel-3"));
    let mut app = blank_app();
    app.add_folders(vec![dir.clone(), second, third]);
    let folder_id = app.folders[0].id;
    app.new_rule_in(folder_id);
    let rid = app.rules.last().unwrap().id;
    app.selected_rule = app.rule_order().iter().position(|r| *r == rid).unwrap();
    app.simple_step = 1;

    let ctx = egui::Context::default();
    load_fonts(&ctx);
    apply_theme(&ctx);
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("simple-folders-open", rid)), true));
    for _ in 0..3 {
        draw_rules(&mut app, &ctx); // plusieurs images : le panneau se déroule puis reste ouvert
    }
    assert_eq!(app.rules.last().unwrap().folder_ids, vec![folder_id], "dessiner ne change pas la sélection");

    // Réduit au minimum : un seul dossier, la règle le garde.
    app.animate_bg = false;
    draw_rules(&mut app, &ctx);
    assert_eq!(app.rules.last().unwrap().folder_ids.len(), 1);
}
