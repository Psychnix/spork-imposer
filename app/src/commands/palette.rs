// SPDX-License-Identifier: GPL-3.0-or-later

//! The search of the command palette (spec `shell.md` 7.2 and 7.3): the hits, how a query is
//! compared (case and accents do not count, every word must start a word) and in which order the
//! hits come. The overlay is in [`super::palette_ui`].

use super::invocation::Invocation;
use super::keymap::Keymap;
use super::lists::ListSource;
use super::registry::{self, CommandSpec, ParamSpec};
use crate::texts::Texts;

/// What a hit is. The order is the order of ties (spec 7.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HitKind {
    /// A command or an item of a list command.
    Command,
    /// A field of the inspector.
    Field,
    /// A panel.
    Panel,
    /// A workspace.
    Workspace,
    /// A sheet of the active document.
    Sheet,
    /// An asset of the library.
    Preset,
    /// A field of the settings page.
    Setting,
    /// A recently opened file.
    File,
}

impl HitKind {
    /// Fluent key of the name.
    #[must_use]
    pub const fn title_key(self) -> &'static str {
        match self {
            HitKind::Command => "ui-palette-kind-command",
            HitKind::Field => "ui-palette-kind-field",
            HitKind::Panel => "ui-palette-kind-panel",
            HitKind::Workspace => "ui-palette-kind-workspace",
            HitKind::Sheet => "ui-palette-kind-sheet",
            HitKind::Preset => "ui-palette-kind-preset",
            HitKind::Setting => "ui-palette-kind-setting",
            HitKind::File => "ui-palette-kind-file",
        }
    }

    /// Every kind.
    pub const ALL: [HitKind; 8] = [
        HitKind::Command,
        HitKind::Field,
        HitKind::Panel,
        HitKind::Workspace,
        HitKind::Sheet,
        HitKind::Preset,
        HitKind::Setting,
        HitKind::File,
    ];
}

/// One line of the result list.
#[derive(Clone, Debug)]
pub struct Hit {
    /// What it is.
    pub kind: HitKind,
    /// The title.
    pub title: String,
    /// The path, in grey behind the title ("Seiten", "Layout 2 › Anordnung").
    pub path: String,
    /// Search words that are not shown.
    pub keywords: String,
    /// What Enter runs.
    pub call: Invocation,
    /// The shortcut, as shown.
    pub shortcut: Option<String>,
    /// The Fluent key of the reason why it cannot run now.
    pub unavailable: Option<&'static str>,
    /// Values the call needs before it runs (the palette asks for them).
    pub params: &'static [ParamSpec],
    title_folded: String,
    path_folded: String,
    keywords_folded: String,
}

impl Hit {
    /// A hit.
    #[must_use]
    pub fn new(
        kind: HitKind,
        title: String,
        path: String,
        keywords: String,
        call: Invocation,
    ) -> Self {
        Self {
            kind,
            title_folded: fold(&title),
            path_folded: fold(&path),
            keywords_folded: fold(&keywords),
            title,
            path,
            keywords,
            call,
            shortcut: None,
            unavailable: None,
            params: &[],
        }
    }

    /// The text that names the call for pins and recents.
    #[must_use]
    pub fn key(&self) -> String {
        self.call.to_text()
    }
}

/// Lower case without accents, for comparing. Covers the Latin letters of the languages of the
/// interface and the combining marks of decomposed text.
#[must_use]
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            '\u{300}'..='\u{36f}' => {}
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => out.push('a'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'ď' | 'đ' => out.push('d'),
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => out.push('e'),
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' => out.push('i'),
            'ł' => out.push('l'),
            'ñ' | 'ń' | 'ň' => out.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => out.push('o'),
            'ř' => out.push('r'),
            'ś' | 'š' | 'ş' => out.push('s'),
            'ť' | 'ţ' => out.push('t'),
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'ź' | 'ž' | 'ż' => out.push('z'),
            c => out.push(c),
        }
    }
    out
}

/// The words of a folded text: runs of letters and digits.
fn words(folded: &str) -> Vec<&str> {
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect()
}

/// What the search needs besides the hits.
#[derive(Clone, Copy, Debug)]
pub struct Query<'a> {
    /// The text typed.
    pub text: &'a str,
    /// Pinned calls (`settings.pinned_commands`), in the order of the settings.
    pub pinned: &'a [String],
    /// Calls used in this session, the last one first.
    pub recents: &'a [String],
}

/// How many recent commands the empty query shows.
pub const RECENT_SHOWN: usize = 5;

/// The hits for a query, best first, as indices into `hits`. The order is the same for the same
/// input.
#[must_use]
pub fn search(hits: &[Hit], query: &Query<'_>) -> Vec<usize> {
    let folded = fold(query.text);
    let tokens = words(&folded);
    if folded.trim().is_empty() {
        return default_list(hits, query);
    }
    if tokens.is_empty() {
        return Vec::new();
    }
    let typed = folded.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut found: Vec<(u8, bool, HitKind, usize, usize)> = Vec::new();
    for (i, hit) in hits.iter().enumerate() {
        let Some(rank) = rank(hit, &typed, &tokens) else {
            continue;
        };
        let key = hit.key();
        let pinned = query.pinned.contains(&key);
        let recent = query
            .recents
            .iter()
            .position(|r| *r == key)
            .unwrap_or(usize::MAX);
        found.push((rank, !pinned, hit.kind, recent, i));
    }
    found.sort_by(|a, b| {
        (a.0, a.1, a.2, a.3)
            .cmp(&(b.0, b.1, b.2, b.3))
            .then_with(|| hits[a.4].title_folded.cmp(&hits[b.4].title_folded))
            .then_with(|| hits[a.4].key().cmp(&hits[b.4].key()))
    });
    found.into_iter().map(|f| f.4).collect()
}

/// The empty query: the pinned calls, then the commands used last in this session.
fn default_list(hits: &[Hit], query: &Query<'_>) -> Vec<usize> {
    let find = |key: &String| hits.iter().position(|h| h.key() == *key);
    let mut out: Vec<usize> = Vec::new();
    for i in query.pinned.iter().filter_map(find) {
        if !out.contains(&i) {
            out.push(i);
        }
    }
    // The five commands used last; those that are pinned stand above already.
    let recent = query
        .recents
        .iter()
        .filter_map(find)
        .filter(|&i| hits[i].kind == HitKind::Command)
        .take(RECENT_SHOWN)
        .collect::<Vec<_>>();
    for i in recent {
        if !out.contains(&i) {
            out.push(i);
        }
    }
    out
}

/// 1: the title starts with the input; 2: every word starts a word of the title; 3: with the path;
/// 4: with the search words. `None` when a word is nowhere.
fn rank(hit: &Hit, typed: &str, tokens: &[&str]) -> Option<u8> {
    let title = words(&hit.title_folded);
    let all_in = |haystacks: &[&Vec<&str>]| {
        tokens
            .iter()
            .all(|t| haystacks.iter().any(|h| h.iter().any(|w| w.starts_with(t))))
    };
    if hit.title_folded.starts_with(typed) {
        return Some(1);
    }
    if all_in(&[&title]) {
        return Some(2);
    }
    let path = words(&hit.path_folded);
    if all_in(&[&title, &path]) {
        return Some(3);
    }
    let keywords = words(&hit.keywords_folded);
    all_in(&[&title, &path, &keywords]).then_some(4)
}

/// What the hits of the commands are made from.
pub struct HitEnv<'a> {
    /// The texts of the interface language.
    pub texts: &'a Texts,
    /// The texts of the other language: their titles and search words count as search words.
    pub other: &'a Texts,
    /// The active keymap.
    pub keymap: &'a Keymap,
    /// Whether a command can run now: `Err` carries the Fluent key of the reason.
    pub status: &'a dyn Fn(&CommandSpec) -> Result<(), &'static str>,
    /// The items of the list commands.
    pub lists: ListSource<'a>,
}

impl std::fmt::Debug for HitEnv<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HitEnv").finish_non_exhaustive()
    }
}

/// The hits of all commands. A list command gives one hit per item, or itself, greyed, while its
/// list is empty. Recent files are hits of the kind file (their path in grey).
#[must_use]
pub fn command_hits(env: &HitEnv<'_>) -> Vec<Hit> {
    let mut out = Vec::new();
    for spec in registry::all() {
        let group = env.texts.get(spec.group.title_key());
        let own = env.texts.get(&spec.title_key());
        let other = env.other.get(&spec.title_key());
        let keywords = format!(
            "{own} {other} {} {}",
            env.texts.get(&spec.keywords_key()),
            env.other.get(&spec.keywords_key())
        );
        let status = (env.status)(spec);
        let shortcut = env.keymap.label(spec.id, env.texts);
        let items = if spec.list {
            env.lists.items(spec.id)
        } else {
            Vec::new()
        };
        if spec.list && !items.is_empty() {
            for item in items {
                let is_file = spec.id == "file.open_recent";
                let (title, path, kind) = if is_file {
                    let path = item.args.get("path").and_then(|p| p.as_str()).unwrap_or("");
                    (item.label.clone(), path.to_owned(), HitKind::File)
                } else {
                    let args = [("item", item.label.as_str())];
                    (
                        env.texts.fmt(&spec.item_key(), &args),
                        group.clone(),
                        HitKind::Command,
                    )
                };
                let other_title = env
                    .other
                    .fmt(&spec.item_key(), &[("item", item.label.as_str())]);
                let mut hit = Hit::new(
                    kind,
                    title,
                    path,
                    format!("{keywords} {other_title}"),
                    Invocation::with(spec.id, item.args),
                );
                hit.unavailable = status.err();
                out.push(hit);
            }
            continue;
        }
        let mut hit = Hit::new(
            HitKind::Command,
            own,
            group,
            keywords,
            Invocation::new(spec.id),
        );
        hit.shortcut = shortcut;
        hit.params = spec.params;
        hit.unavailable = match status {
            Err(why) => Some(why),
            Ok(()) if spec.list => Some("ui-menu-list-empty"),
            Ok(()) => None,
        };
        out.push(hit);
    }
    out
}

#[cfg(test)]
mod tests {
    use spork_i18n::Lang;
    use spork_session::Settings;

    use super::*;
    use crate::commands::keymap::{Os, Preset};

    fn hit(title: &str, path: &str, keywords: &str, id: &str) -> Hit {
        Hit::new(
            HitKind::Command,
            title.into(),
            path.into(),
            keywords.into(),
            Invocation::new(id),
        )
    }

    fn found(hits: &[Hit], text: &str) -> Vec<String> {
        search(
            hits,
            &Query {
                text,
                pinned: &[],
                recents: &[],
            },
        )
        .into_iter()
        .map(|i| hits[i].call.id.clone())
        .collect()
    }

    #[test]
    fn accents_and_case_do_not_count() {
        assert_eq!(fold("Größe ÄÖÜ Éclair"), "grosse aou eclair");
        assert_eq!(fold("e\u{301}"), "e", "decomposed accent");
        assert_eq!(fold("Anschnitt"), "anschnitt");
    }

    #[test]
    fn every_word_must_start_a_word() {
        let hits = [
            hit("Seiten drehen", "Seiten", "", "a"),
            hit("Drehung der Seite", "", "", "b"),
            hit("Dreieck", "", "", "c"),
        ];
        assert_eq!(found(&hits, "dreh seit"), ["b", "a"]);
        assert_eq!(
            found(&hits, "eck"),
            Vec::<String>::new(),
            "inside a word is no start"
        );
        assert_eq!(found(&hits, "DRE"), ["b", "c", "a"]);
        assert_eq!(found(&hits, "%"), Vec::<String>::new());
        assert_eq!(
            found(&hits, "dreh xyz"),
            Vec::<String>::new(),
            "every word must match"
        );
    }

    #[test]
    fn the_rank_is_title_start_then_title_words_then_path_then_keywords() {
        let hits = [
            hit("Rand setzen", "Bogen", "", "starts-longer"),
            hit("Bogen drehen", "Seiten", "rand", "keyword"),
            hit("Rand", "Bogen", "", "starts-exact"),
            hit("Drehen", "Rand", "", "path"),
            hit("Den Rand setzen", "Bogen", "", "title-word"),
        ];
        assert_eq!(
            found(&hits, "rand"),
            [
                "starts-exact",
                "starts-longer",
                "title-word",
                "path",
                "keyword"
            ]
        );
    }

    #[test]
    fn a_pinned_hit_comes_before_one_that_is_not_pinned_of_the_same_rank() {
        let hits = [
            hit("Rand A", "", "", "a"),
            hit("Rand B", "", "", "b"),
            hit("Rand C", "", "", "c"),
        ];
        let pinned = ["c".to_owned()];
        let recents = ["b".to_owned(), "a".to_owned()];
        let order = |pinned: &[String], recents: &[String]| {
            search(
                &hits,
                &Query {
                    text: "rand",
                    pinned,
                    recents,
                },
            )
            .into_iter()
            .map(|i| hits[i].call.id.clone())
            .collect::<Vec<_>>()
        };
        assert_eq!(order(&[], &[]), ["a", "b", "c"], "alphabetical");
        assert_eq!(
            order(&[], &recents),
            ["b", "a", "c"],
            "recent before the rest"
        );
        assert_eq!(order(&pinned, &recents), ["c", "b", "a"], "pinned first");
    }

    #[test]
    fn the_kind_breaks_ties_in_the_order_of_the_spec() {
        let mut hits = Vec::new();
        for kind in [
            HitKind::File,
            HitKind::Setting,
            HitKind::Command,
            HitKind::Sheet,
            HitKind::Panel,
        ] {
            hits.push(Hit::new(
                kind,
                "Bogen".into(),
                String::new(),
                String::new(),
                Invocation::new(&format!("{kind:?}")),
            ));
        }
        assert_eq!(
            found(&hits, "bogen"),
            ["Command", "Panel", "Sheet", "Setting", "File"]
        );
    }

    #[test]
    fn the_empty_query_lists_pinned_calls_and_the_last_five_commands() {
        let hits: Vec<Hit> = (0..9)
            .map(|i| hit(&format!("Befehl {i}"), "", "", &format!("c{i}")))
            .collect();
        let pinned = ["c7".to_owned(), "c3".to_owned(), "gone".to_owned()];
        let recents: Vec<String> = (0..9).rev().map(|i| format!("c{i}")).collect();
        let order: Vec<_> = search(
            &hits,
            &Query {
                text: "",
                pinned: &pinned,
                recents: &recents,
            },
        )
        .into_iter()
        .map(|i| hits[i].call.id.clone())
        .collect();
        assert_eq!(order, ["c7", "c3", "c8", "c6", "c5", "c4"]);
        assert!(
            search(
                &hits,
                &Query {
                    text: "  ",
                    pinned: &[],
                    recents: &[]
                }
            )
            .is_empty()
        );
    }

    #[test]
    fn the_same_input_gives_the_same_order() {
        let hits: Vec<Hit> = (0..30)
            .map(|i| hit(&format!("Rand {}", i % 4), "p", "", &format!("c{i}")))
            .collect();
        assert_eq!(found(&hits, "rand"), found(&hits, "rand"));
    }

    fn env_hits(
        lang: Lang,
        settings: &Settings,
        status: &dyn Fn(&CommandSpec) -> Result<(), &'static str>,
    ) -> Vec<Hit> {
        let other = if lang == Lang::De { Lang::En } else { Lang::De };
        let (texts, other) = (Texts::new(lang), Texts::new(other));
        let keymap = Keymap::preset(Preset::Standard, Os::Linux);
        command_hits(&HitEnv {
            texts: &texts,
            other: &other,
            keymap: &keymap,
            status,
            lists: ListSource::new(settings, &texts),
        })
    }

    /// Spec `commands.md` 15 no. 2.
    #[test]
    fn every_command_is_in_the_palette() {
        let settings = Settings {
            recent_files: vec!["/jobs/Katalog.sporkjob".into()],
            ..Settings::default()
        };
        for lang in Lang::ALL {
            let hits = env_hits(lang, &settings, &|_| Ok(()));
            let texts = Texts::new(lang);
            for spec in registry::all() {
                let title = texts.get(&spec.title_key());
                let ids: Vec<String> = found(&hits, &title);
                assert!(
                    ids.iter().any(|id| id == spec.id),
                    "{lang}: \"{title}\" does not find {}",
                    spec.id
                );
            }
        }
    }

    #[test]
    fn the_words_of_the_other_language_count() {
        let hits = env_hits(Lang::De, &Settings::default(), &|_| Ok(()));
        assert!(found(&hits, "rotate clockwise").contains(&"pages.rotate.cw".to_owned()));
        let hits = env_hits(Lang::En, &Settings::default(), &|_| Ok(()));
        assert!(found(&hits, "drehen").contains(&"pages.rotate.cw".to_owned()));
    }

    #[test]
    fn a_hit_shows_menu_name_shortcut_and_the_reason_when_it_cannot_run() {
        let status = |c: &CommandSpec| {
            if c.id == "file.save" {
                Err("cmd-why-writable")
            } else {
                Ok(())
            }
        };
        let hits = env_hits(Lang::De, &Settings::default(), &status);
        let save = hits.iter().find(|h| h.call.id == "file.save").unwrap();
        assert_eq!(save.path, "Datei");
        assert_eq!(save.shortcut.as_deref(), Some("Strg+S"));
        assert_eq!(save.unavailable, Some("cmd-why-writable"));
        let open = hits.iter().find(|h| h.call.id == "file.open").unwrap();
        assert_eq!(open.unavailable, None);
    }

    #[test]
    fn list_items_are_hits_of_their_own() {
        let settings = Settings {
            recent_files: vec![
                "/jobs/Katalog.sporkjob".into(),
                "/jobs/Flyer.sporkjob".into(),
            ],
            ui_scale: 1.25,
            ..Settings::default()
        };
        let hits = env_hits(Lang::De, &settings, &|_| Ok(()));
        let files: Vec<_> = hits.iter().filter(|h| h.kind == HitKind::File).collect();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].title, "Katalog.sporkjob");
        assert_eq!(files[0].path, "/jobs/Katalog.sporkjob");
        assert_eq!(
            files[0].call.str_arg("path"),
            Some("/jobs/Katalog.sporkjob")
        );
        // The recent file is found by the title of its command, too.
        assert!(found(&hits, "zuletzt geöffnet").contains(&"file.open_recent".to_owned()));
        // UI scales: one hit per item, none for the list command itself.
        let scales: Vec<_> = hits
            .iter()
            .filter(|h| h.call.id == "view.ui_scale")
            .collect();
        assert_eq!(scales.len(), crate::commands::lists::UI_SCALES.len());
        assert_eq!(scales[0].title, "UI-Skalierung: 80 %");
        // A list without items is one greyed hit.
        let format = hits.iter().find(|h| h.call.id == "sheet.format").unwrap();
        assert_eq!(format.unavailable, Some("ui-menu-list-empty"));
    }

    #[test]
    fn a_command_with_parameters_carries_them() {
        let hits = env_hits(Lang::En, &Settings::default(), &|_| Ok(()));
        let percent = hits
            .iter()
            .find(|h| h.call.id == "pages.scale.percent")
            .unwrap();
        assert_eq!(percent.params.len(), 1);
        assert_eq!(percent.params[0].name, "percent");
    }
}
