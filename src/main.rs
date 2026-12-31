#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! GeneCraft desktop entry point.
//!
//! Usage:
//!   genecraft [FILE]...                          open .dna / GenBank / EMBL / FASTA / trace files
//!   genecraft --screenshot <FILE.png> [FILE]...  draw the window, save a PNG and exit

use eframe::egui;
use std::path::PathBuf;

const HELP: &str = "GeneCraft - native DNA analysis and cloning workbench

USAGE:
    genecraft [FILE]... [--screenshot <FILE.png>]

ARGS:
    FILE                      Open a .dna, GenBank, EMBL, FASTA, UniProt, PIR, FASTQ, SCF or
                              ABI (.ab1) trace file at startup (several files may be given; the
                              last one becomes active)

OPTIONS:
    --screenshot <FILE.png>   Draw the window for a moment, save a PNG screenshot to
                              FILE.png and exit (the window is opened without focus)
    --view <NAME>             Start on a view: map, sequence, enzymes, features,
                              primers, history, gel or trace
    --dialog <NAME>           Open a dialog at startup (for example cloning, pcr, gg,
                              gibson, primerdesign, order, proteintools, proteingel (sds, native),
                              gateway, detect, gel, feature, primer, align, orf,
                              codon, revtrans, recipe, props, props_protein, crispr, primerdb, online,
                              mapexport, swissmodel, download, fold, mol, assemble, portal, upgrade, newdoc,
                              about, prefs, reagents; adding _run to
                              orf, fold, mol, assemble, align, gateway or upgrade performs that
                              dialog's action immediately)
    --rc                      Show the reverse complement (bottom strand) in the Sequence view
    --sel <S-E>               Select bases S..E (1-based, inclusive) at startup
    --tour [STEP]             Open the guided tour of the main window at startup (optionally at
                              a given step number); also available from Help and Edit > Preferences
    --lang <CODE>             Interface language: en (English), ja (日本語) or zh (简体中文);
                              can also be switched at runtime from Edit > Preferences
    --theme <MODE>            Colour scheme: system (follows the OS), light or dark
                              (defaults for --lang and --theme come from the saved settings)
    --size <WxH>              Window size at startup (default 1440x900)
    --project <DIR>           Open the experiment workspace on the project in DIR at startup
    --ws-view <VIEW>          Workspace view to show with --project: documents (default),
                              results, review or presets
    --party                   Preview the wordmark party-popper animation (easter egg)
    --portal <DIR>            Run the team web portal without the desktop window: serve
                              the shared folder DIR over HTTP so collaborators can browse,
                              inspect, upload and download sequences and leave comments
    --port <N>                Port for --portal (default 8787)
    --check-update            Check GitHub Releases for a newer GeneCraft, print the
                              result and exit (self-upgrade; exit code 1 if offline)
    --validate-reagents [DIR] Validate the bundled reagent catalog packages (and local
                              packages in DIR, or in <config>/reagents/packages when DIR is
                              omitted), print the per-provider coverage report and exit
                              (exit code 1 when a package has diagnostics)
    --reagent-sources         Print the reagent source table (docs/reagent-sources.md) generated
                              from the bundled registry and exit
    --mcp                     Run the GeneCraft Model Context Protocol (MCP) server on
                              stdin/stdout (also `genecraft mcp`): JSON-RPC 2.0 tools for AI
                              agents to open sequence files and run the analyses and bench
                              calculators, see docs/mcp.md
    -h, --help                Show this help
    -V, --version             Show the version

FILES:
    Settings (theme, language, tour, panels) are saved in the user configuration folder:
      Linux    $XDG_CONFIG_HOME/genecraft/settings.db  (default ~/.config/genecraft)
      macOS    ~/Library/Application Support/GeneCraft/settings.db
      Windows  %APPDATA%\\GeneCraft\\settings.db
    Cached downloads live in the user cache folder (~/.cache/genecraft, ~/Library/Caches/GeneCraft
    or %LOCALAPPDATA%\\GeneCraft\\cache). GENECRAFT_CONFIG_DIR and GENECRAFT_CACHE_DIR override both.
    File dialogs use the operating system's own chooser (zenity/kdialog on Linux, the macOS panel,
    PowerShell on Windows) and start in the folder of the last opened or saved file; set
    GENECRAFT_BUILTIN_DIALOG=1 to always use the built-in file browser instead.";

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // preferences saved by earlier sessions (theme, language, tour, panels)
    let stored_settings = genecraft::settings::load();
    let mut lang_set = false;
    let mut theme_set = false;
    let mut screenshot: Option<PathBuf> = None;
    let mut open_files: Vec<PathBuf> = Vec::new();
    let mut startup_view: Option<String> = None;
    let mut startup_dialog: Option<String> = None;
    let mut rc_display = false;
    let mut selection: Option<(usize, usize)> = None;
    let mut theme_mode = genecraft::ui::theme::ThemeMode::System;
    let mut window_size: Option<[f32; 2]> = None;
    let mut preview_party = false;
    let mut tour_start: Option<usize> = None;
    let mut portal_dir: Option<PathBuf> = None;
    let mut portal_port: Option<u16> = None;
    let mut ws_project: Option<PathBuf> = None;
    let mut ws_view: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if (a == "--project" || a == "--ws-view") && i + 1 < args.len() {
            if a == "--project" {
                ws_project = Some(PathBuf::from(&args[i + 1]));
            } else {
                ws_view = Some(args[i + 1].clone());
            }
            i += 2;
            continue;
        } else if (a == "--view" || a == "--dialog") && i + 1 < args.len() {
            if a == "--view" {
                startup_view = Some(args[i + 1].clone());
            } else {
                startup_dialog = Some(args[i + 1].clone());
            }
            i += 2;
            continue;
        } else if a == "--screenshot" {
            if i + 1 < args.len() {
                screenshot = Some(PathBuf::from(&args[i + 1]));
                i += 2;
                continue;
            } else {
                eprintln!("error: --screenshot requires a file path argument, e.g. --screenshot shot.png");
                std::process::exit(2);
            }
        } else if a == "--lang" && i + 1 < args.len() {
            match genecraft::i18n::Lang::from_code(&args[i + 1]) {
                Some(l) => {
                    genecraft::i18n::set_lang(l);
                    lang_set = true;
                }
                None => {
                    eprintln!("error: unknown language '{}' (expected en, ja or zh)", args[i + 1]);
                    std::process::exit(2);
                }
            }
            i += 2;
            continue;
        } else if a == "--theme" && i + 1 < args.len() {
            match genecraft::ui::theme::ThemeMode::from_arg(&args[i + 1]) {
                Some(m) => {
                    theme_mode = m;
                    theme_set = true;
                }
                None => {
                    eprintln!("error: unknown theme '{}' (expected system, light or dark)", args[i + 1]);
                    std::process::exit(2);
                }
            }
            i += 2;
            continue;
        } else if a == "--size" && i + 1 < args.len() {
            if let Some((w, h)) = args[i + 1]
                .split_once(['x', 'X'])
                .and_then(|(x, y)| Some((x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?)))
            {
                if w >= 320.0 && h >= 240.0 {
                    window_size = Some([w, h]);
                }
            }
            i += 2;
            continue;
        } else if a == "--portal" && i + 1 < args.len() {
            portal_dir = Some(PathBuf::from(&args[i + 1]));
            i += 2;
            continue;
        } else if a == "--port" && i + 1 < args.len() {
            match args[i + 1].parse::<u16>() {
                Ok(p) if p >= 1 => portal_port = Some(p),
                _ => {
                    eprintln!("error: --port expects a number between 1 and 65535");
                    std::process::exit(2);
                }
            }
            i += 2;
            continue;
        } else if a == "--check-update" {
            return run_check_update_cli();
        } else if a == "--tour" {
            if i + 1 < args.len() {
                if let Ok(n) = args[i + 1].parse::<usize>() {
                    tour_start = Some(n);
                    i += 2;
                    continue;
                }
            }
            tour_start = Some(0);
        } else if a == "--party" {
            preview_party = true;
        } else if a == "--rc" {
            rc_display = true;
        } else if a == "--sel" && i + 1 < args.len() {
            if let Some((s, e)) = args[i + 1]
                .split_once('-')
                .and_then(|(x, y)| Some((x.trim().parse::<usize>().ok()?, y.trim().parse::<usize>().ok()?)))
            {
                if s >= 1 && e >= s {
                    selection = Some((s - 1, e));
                }
            }
            i += 2;
            continue;
        } else if a == "--validate-reagents" {
            let dir = if i + 1 < args.len() && !args[i + 1].starts_with("--") { Some(PathBuf::from(&args[i + 1])) } else { None };
            return run_validate_reagents_cli(dir.as_deref());
        } else if a == "--reagent-sources" {
            return run_reagent_sources_cli();
        } else if a == "--mcp" || (a == "mcp" && i == 0) {
            std::process::exit(genecraft::mcp::serve_stdio());
        } else if a == "--help" || a == "-h" {
            println!("{}", HELP);
            return Ok(());
        } else if a == "--version" || a == "-V" {
            println!("genecraft {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        } else if a.starts_with("--") {
            eprintln!("error: unknown option '{}'\n\n{}", a, HELP);
            std::process::exit(2);
        } else {
            open_files.push(PathBuf::from(a));
        }
        i += 1;
    }

    if let Some(dir) = portal_dir {
        return run_portal_cli(&dir, portal_port.unwrap_or(8787));
    }

    // Saved preferences are the defaults; command-line options override them for this run only.
    if !lang_set {
        if let Some(l) = genecraft::i18n::Lang::from_code(&stored_settings.lang) {
            genecraft::i18n::set_lang(l);
        }
    }
    if !theme_set {
        if let Some(m) = genecraft::ui::theme::ThemeMode::from_arg(&stored_settings.theme) {
            theme_mode = m;
        }
    }

    let [win_w, win_h] = window_size.unwrap_or([1440.0, 900.0]);
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([win_w, win_h])
        .with_min_inner_size([1024.0, 640.0])
        .with_title("GeneCraft")
        .with_app_id("genecraft");
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    if screenshot.is_some() {
        // Open the window without taking focus; the app keeps drawing while unfocused.
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    if screenshot.is_some() {
        // On macOS do not activate the app when taking a screenshot.
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            builder.with_activate_ignoring_other_apps(false);
        }));
    }

    let shot = screenshot.clone();
    let files = open_files.clone();
    let view = startup_view.clone();
    let dialog = startup_dialog.clone();
    let stored = stored_settings.clone();
    let ws_project = ws_project.clone();
    let ws_view = ws_view.clone();
    eframe::run_native(
        "GeneCraft",
        options,
        Box::new(move |cc| {
            let mut app = genecraft::ui::App::new(cc, shot.clone(), files.clone(), view.clone(), dialog.clone(), rc_display, selection, theme_mode, preview_party, tour_start, stored.clone());
            if let Some(dir) = &ws_project {
                app.workspace.open_project(&dir.display().to_string());
                app.workspace.view = match ws_view.as_deref() {
                    Some("results") => genecraft::ui::workspace_ui::WsView::Results,
                    Some("review") => genecraft::ui::workspace_ui::WsView::Review,
                    Some("presets") => genecraft::ui::workspace_ui::WsView::Presets,
                    _ => genecraft::ui::workspace_ui::WsView::Documents,
                };
                if app.workspace.visible && app.workspace.selected.is_empty() {
                    if let Some(id) = app.workspace.visible_ids().first().cloned() {
                        app.workspace.click_row(&id, false, false);
                    }
                }
            }
            Ok(Box::new(app))
        }),
    )
}

/// Window / taskbar icon: the GeneCraft logo (`assets/genecraft-256.png`, rendered from
/// `assets/genecraft.svg`), embedded in the binary so it works from any directory.
fn window_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/genecraft-256.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = (img.width(), img.height());
    if width == 0 || height == 0 {
        return None;
    }
    Some(egui::IconData { rgba: img.into_raw(), width, height })
}

/// Headless team web portal (`--portal <DIR>`): serve the shared folder until the process is stopped.
fn run_portal_cli(dir: &std::path::Path, port: u16) -> eframe::Result<()> {
    let portal = match genecraft::portal::Portal::start(dir, port) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {}", e);
            std::process::exit(1);
        }
    };
    println!("GeneCraft Team Web Portal");
    println!("  shared folder: {}", portal.dir().display());
    for u in portal.urls() {
        println!("  address:       {}", u);
    }
    println!("Press Ctrl+C to stop.");
    let key = |a: &genecraft::portal::Activity| (a.time.clone(), a.who.clone(), a.what.clone());
    let mut last: Option<(String, String, String)> = None;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(400));
        let act = portal.activity();
        if let Some(top) = act.first() {
            let k = key(top);
            if last.as_ref() != Some(&k) {
                let known = last.as_ref().map(|l| act.iter().any(|a| &key(a) == l)).unwrap_or(false);
                let mut fresh = Vec::new();
                for a in &act {
                    if known && Some(&key(a)) == last.as_ref() {
                        break;
                    }
                    fresh.push(a.clone());
                }
                for a in fresh.iter().rev() {
                    println!("[{}] {} {}", a.time, a.who, a.what);
                }
                last = Some(k);
            }
        }
    }
}

/// Headless reagent catalog validation (`--validate-reagents [DIR]`): validate the bundled
/// packages and the local packages of DIR (or of `<config>/reagents/packages`), print the
/// per-provider coverage report and exit with code 1 when anything has diagnostics.
fn run_validate_reagents_cli(local_dir: Option<&std::path::Path>) -> eframe::Result<()> {
    let dir = match local_dir {
        Some(d) => d.to_path_buf(),
        None => genecraft::settings::config_dir().join("reagents").join("packages"),
    };
    let reg = genecraft::reagents::Registry::installed(if dir.is_dir() { Some(dir.as_path()) } else { None });
    print!("{}", genecraft::reagents::coverage_report(&reg));
    if local_dir.is_some() && !dir.is_dir() {
        println!("note: {} is not a directory; only the bundled packages were validated", dir.display());
    }
    let problems = genecraft::reagents::validate_registry(&reg);
    if problems.is_empty() {
        println!("validation: ok ({} packages, {} products, {} sources)", reg.packages.len(), reg.packages.iter().map(|p| p.products.len()).sum::<usize>(), reg.packages.iter().map(|p| p.sources.len()).sum::<usize>());
        return Ok(());
    }
    for e in &problems {
        println!("validation problem: {}", e);
    }
    std::process::exit(1);
}

/// Print the generated source table (`docs/reagent-sources.md`) from the bundled registry.
fn run_reagent_sources_cli() -> eframe::Result<()> {
    let reg = genecraft::reagents::Registry::bundled();
    print!("{}", genecraft::reagents::sources_markdown(&reg));
    if !reg.diagnostics.is_empty() {
        eprintln!("warning: {} bundled package diagnostics", reg.diagnostics.len());
        std::process::exit(1);
    }
    Ok(())
}

/// Headless self-upgrade check (`--check-update`): ask GitHub Releases for the latest version.
fn run_check_update_cli() -> eframe::Result<()> {
    use genecraft::upgrade::{self, Platform, SystemRunner};
    let current = upgrade::current_version();
    let platform = Platform::current();
    println!("GeneCraft {} ({})", current, platform.label());
    match upgrade::run_check(current, platform, &SystemRunner) {
        Ok(check) => {
            if check.newer {
                println!("New release available: {} (you have v{})", check.release.tag, current);
                match &check.asset {
                    Some(a) => println!("Package: {} ({})", a.name, upgrade::fmt_bytes(a.size)),
                    None => println!("This release has no installer for this platform."),
                }
                if !check.release.url.is_empty() {
                    println!("Release page: {}", check.release.url);
                }
                println!("Open Help > Check for Updates in the app to install it.");
            } else {
                println!("Up to date: v{} is the latest release.", check.release.version());
            }
            Ok(())
        }
        Err(e) => {
            eprintln!("Update check failed: {}", e);
            std::process::exit(1);
        }
    }
}
