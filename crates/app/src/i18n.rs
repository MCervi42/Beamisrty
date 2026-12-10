// SPDX-License-Identifier: AGPL-3.0-or-later
//! Interface languages.
//!
//! Texts are written in English in the code and wrapped in [`t`]. Each other
//! language is a file in `locales/` with one `English<TAB>Translation` pair
//! per line; a text with no translation is shown in English. To add a
//! language: copy `locales/ru.tsv`, translate the right-hand column, and add
//! it to [`Lang`].

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Lang {
    #[default]
    English,
    Russian,
    Chinese,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::English, Lang::Russian, Lang::Chinese];

    /// The language's own name.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::English => "English",
            Lang::Russian => "Русский",
            Lang::Chinese => "中文（简体）",
        }
    }

    fn table(self) -> Option<&'static str> {
        match self {
            Lang::English => None,
            Lang::Russian => Some(include_str!("../locales/ru.tsv")),
            Lang::Chinese => Some(include_str!("../locales/zh.tsv")),
        }
    }

    /// Needs a font with CJK glyphs.
    pub fn needs_cjk(self) -> bool {
        self == Lang::Chinese
    }
}

static CURRENT: RwLock<Lang> = RwLock::new(Lang::English);

type Table = HashMap<&'static str, &'static str>;

fn tables() -> &'static [(Lang, Table)] {
    static T: OnceLock<Vec<(Lang, Table)>> = OnceLock::new();
    T.get_or_init(|| {
        Lang::ALL
            .iter()
            .filter_map(|&l| Some((l, parse(l.table()?))))
            .collect()
    })
}

/// Parses `English<TAB>Translation` lines. `\n` in either column means a
/// line break.
fn parse(src: &'static str) -> Table {
    let unescape = |s: &'static str| -> &'static str {
        if s.contains("\\n") {
            Box::leak(s.replace("\\n", "\n").into_boxed_str())
        } else {
            s
        }
    };
    src.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let (en, tr) = l.split_once('\t')?;
            (!tr.trim().is_empty()).then(|| (unescape(en), unescape(tr.trim_end())))
        })
        .collect()
}

pub fn set_language(l: Lang) {
    *CURRENT.write().expect("language lock") = l;
}

pub fn language() -> Lang {
    *CURRENT.read().expect("language lock")
}

/// The text in the current language (English when there's no translation).
pub fn t(en: &'static str) -> &'static str {
    let l = language();
    if l == Lang::English {
        return en;
    }
    tables()
        .iter()
        .find(|(x, _)| *x == l)
        .and_then(|(_, tbl)| tbl.get(en).copied())
        .unwrap_or(en)
}

/// Same as [`t`]; the short name used across the interface code.
pub fn tr(en: &'static str) -> &'static str {
    t(en)
}

/// "Cut" for the clipboard: its own entry, as "Cut" is the laser's cut
/// elsewhere ("Резка", not "Вырезать").
pub fn clip_cut() -> &'static str {
    let s = t("Cut to clipboard");
    if s == "Cut to clipboard" {
        "Cut"
    } else {
        s
    }
}

/// Like [`t`] for texts with `{}` placeholders, filled in order.
pub fn tf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut parts = t(en).split("{}");
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    for (i, p) in parts.enumerate() {
        if let Some(a) = args.get(i) {
            out.push_str(&a.to_string());
        }
        out.push_str(p);
    }
    out
}

/// Finds a system font with Chinese glyphs, for when Chinese is chosen.
pub fn cjk_font() -> Option<(Vec<u8>, u32)> {
    let candidates: &[(&str, u32)] = if cfg!(target_os = "macos") {
        &[
            ("/System/Library/Fonts/PingFang.ttc", 0),
            ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
            ("/System/Library/Fonts/STHeiti Light.ttc", 0),
            ("/Library/Fonts/Arial Unicode.ttf", 0),
        ]
    } else if cfg!(windows) {
        &[
            ("C:\\Windows\\Fonts\\msyh.ttc", 0),
            ("C:\\Windows\\Fonts\\simhei.ttf", 0),
            ("C:\\Windows\\Fonts\\simsun.ttc", 0),
        ]
    } else {
        &[
            ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
            ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 2),
            ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
            (
                "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
                0,
            ),
        ]
    };
    candidates
        .iter()
        .find_map(|(p, i)| std::fs::read(p).ok().map(|d| (d, *i)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_parse_and_have_no_bad_lines() {
        for l in [Lang::Russian, Lang::Chinese] {
            let src = l.table().unwrap();
            for (n, line) in src.lines().enumerate() {
                if line.starts_with('#') || line.trim().is_empty() {
                    continue;
                }
                let (en, tr) = line
                    .split_once('\t')
                    .unwrap_or_else(|| panic!("{l:?} line {}: no tab: {line}", n + 1));
                assert_eq!(
                    en.matches("{}").count(),
                    tr.matches("{}").count(),
                    "{l:?} line {}: placeholders differ",
                    n + 1
                );
            }
            assert!(!parse(src).is_empty());
        }
    }

    #[test]
    fn fallback_and_placeholders() {
        assert_eq!(t("no such text"), "no such text");
        assert_eq!(tf("{} of {}", &[&1, &2]), "1 of 2");
    }
}
