//! Minimal Discord-flavoured markdown: **bold**, *italic*, __underline__, ~~strike~~,
//! `code`, ```code blocks```, links and @mentions.

use crate::theme::*;
use eframe::egui::{self, Frame, Margin, RichText};
use ferrochat::protocol::UserId;
use std::collections::HashMap;

#[derive(Clone, Copy, Default, PartialEq)]
struct Style {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    code: bool,
}

enum Seg {
    Text(String, Style),
    Link(String),
    Mention { label: String, user: Option<UserId>, me: bool },
}

pub struct MentionCtx<'a> {
    /// lowercase username -> (id, display name)
    pub users: &'a HashMap<String, (UserId, String)>,
    pub my_id: UserId,
}

/// Does `content` mention the given username (or everyone)?
pub fn mentions(content: &str, username: &str) -> bool {
    let lc = content.to_lowercase();
    lc.contains("@everyone") || lc.contains("@here") || {
        let needle = format!("@{}", username.to_lowercase());
        lc.match_indices(&needle).any(|(i, _)| {
            lc[i + needle.len()..].chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '.'))
        })
    }
}

/// Render message content. Returns a clicked mention, if any.
pub fn render(ui: &mut egui::Ui, content: &str, ctx: &MentionCtx, size: f32) -> Option<UserId> {
    let mut clicked = None;
    let parts: Vec<&str> = content.split("```").collect();
    for (i, part) in parts.iter().enumerate() {
        if i % 2 == 1 && i != parts.len() - 1 {
            // fenced code block (first line may be a language tag)
            let mut code = part.strip_prefix('\n').unwrap_or(part);
            if let Some((first, rest)) = code.split_once('\n') {
                if !first.is_empty() && !first.contains(' ') && first.len() < 15 {
                    code = rest;
                }
            }
            Frame::new()
                .fill(BG_CODE)
                .corner_radius(10)
                .inner_margin(Margin::same(10))
                .stroke(egui::Stroke::new(1.0_f32, GLASS_BORDER))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(code.trim_end()).monospace().size(size - 1.5).color(TEXT));
                });
        } else {
            let text = if i % 2 == 1 { format!("```{part}") } else { part.to_string() };
            let text = text.trim_matches('\n');
            if text.is_empty() {
                continue;
            }
            for line in text.split('\n') {
                let quote = line.starts_with("> ");
                let line = if quote { &line[2..] } else { line };
                let segs = linkify(parse_inline(line), ctx);
                let mut draw = |ui: &mut egui::Ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if segs.is_empty() {
                            ui.label(RichText::new(" ").size(size));
                        }
                        for s in &segs {
                            match s {
                                Seg::Text(t, st) => {
                                    let mut rt =
                                        RichText::new(t).size(size).color(if st.bold { TEXT_BRIGHT } else { TEXT });
                                    if st.bold {
                                        rt = rt.family(bold());
                                    }
                                    if st.italic {
                                        rt = rt.italics();
                                    }
                                    if st.underline {
                                        rt = rt.underline();
                                    }
                                    if st.strike {
                                        rt = rt.strikethrough();
                                    }
                                    if st.code {
                                        rt = rt.code().size(size - 1.5);
                                    }
                                    ui.label(rt);
                                }
                                Seg::Link(url) => {
                                    ui.hyperlink_to(RichText::new(url).size(size).color(LINK), url);
                                }
                                Seg::Mention { label, user, me } => {
                                    let bg = if *me { ACCENT.gamma_multiply(0.45) } else { LINK.gamma_multiply(0.25) };
                                    let r = ui.add(
                                        egui::Label::new(
                                            RichText::new(label).size(size).color(TEXT_BRIGHT).background_color(bg),
                                        )
                                        .sense(egui::Sense::click()),
                                    );
                                    if r.clicked() {
                                        clicked = *user;
                                    }
                                }
                            }
                        }
                    });
                };
                if quote {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(4.0, size + 4.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 2.0, MUTED);
                        ui.add_space(6.0);
                        ui.vertical(draw);
                    });
                } else {
                    draw(ui);
                }
            }
        }
    }
    clicked
}

/// A markdown marker and the style flag it toggles.
type Toggle = (&'static [char], fn(&mut Style) -> &mut bool);

fn parse_inline(s: &str) -> Vec<(String, Style)> {
    let chars: Vec<char> = s.chars().collect();
    let mut out: Vec<(String, Style)> = vec![];
    let mut cur = String::new();
    let mut style = Style::default();
    let mut i = 0;
    let push = |out: &mut Vec<(String, Style)>, cur: &mut String, st: Style| {
        if !cur.is_empty() {
            out.push((std::mem::take(cur), st));
        }
    };
    let find = |from: usize, pat: &[char]| -> Option<usize> {
        (from..chars.len().saturating_sub(pat.len() - 1)).find(|&j| chars[j..j + pat.len()] == *pat)
    };
    while i < chars.len() {
        let c = chars[i];
        // inline code: everything literal until the closing backtick
        if c == '`' && !style.code {
            if let Some(end) = find(i + 1, &['`']) {
                push(&mut out, &mut cur, style);
                let code: String = chars[i + 1..end].iter().collect();
                out.push((code, Style { code: true, ..style }));
                i = end + 1;
                continue;
            }
        }
        let toggles: [Toggle; 4] = [
            (&['*', '*'], |s| &mut s.bold),
            (&['_', '_'], |s| &mut s.underline),
            (&['~', '~'], |s| &mut s.strike),
            (&['*'], |s| &mut s.italic),
        ];
        let mut matched = false;
        for (pat, field) in toggles {
            if chars[i..].starts_with(pat) {
                let mut probe = style;
                let on = *field(&mut probe);
                // opening marker needs a closing one later and no space right after it
                let ok = if on {
                    true
                } else {
                    let next = chars.get(i + pat.len());
                    next.is_some_and(|n| !n.is_whitespace()) && find(i + pat.len() + 1, pat).is_some()
                };
                if ok {
                    push(&mut out, &mut cur, style);
                    *field(&mut style) = !on;
                    i += pat.len();
                    matched = true;
                    break;
                }
            }
        }
        if matched {
            continue;
        }
        if c == '\\' && i + 1 < chars.len() && "*_~`\\".contains(chars[i + 1]) {
            cur.push(chars[i + 1]);
            i += 2;
            continue;
        }
        cur.push(c);
        i += 1;
    }
    push(&mut out, &mut cur, style);
    out
}

fn linkify(parts: Vec<(String, Style)>, ctx: &MentionCtx) -> Vec<Seg> {
    let mut out = vec![];
    for (text, st) in parts {
        if st.code {
            out.push(Seg::Text(text, st));
            continue;
        }
        let mut buf = String::new();
        // split keeping whitespace so spacing is preserved
        let mut word = String::new();
        let flush_word = |word: &mut String, buf: &mut String, out: &mut Vec<Seg>| {
            if word.is_empty() {
                return;
            }
            let w = std::mem::take(word);
            if w.starts_with("http://") || w.starts_with("https://") {
                if !buf.is_empty() {
                    out.push(Seg::Text(std::mem::take(buf), st));
                }
                out.push(Seg::Link(w));
            } else if let Some(name) = w.strip_prefix('@') {
                let trimmed: String =
                    name.chars().take_while(|c| !matches!(c, ',' | '!' | '?' | ':' | ';' | ')')).collect();
                let rest = &name[trimmed.len()..];
                let key = trimmed.to_lowercase();
                let hit = if key == "everyone" || key == "here" {
                    Some((None, format!("@{key}"), true))
                } else {
                    ctx.users.get(&key).map(|(id, display)| (Some(*id), format!("@{display}"), *id == ctx.my_id))
                };
                match hit {
                    Some((user, label, me)) => {
                        if !buf.is_empty() {
                            out.push(Seg::Text(std::mem::take(buf), st));
                        }
                        out.push(Seg::Mention { label, user, me });
                        buf.push_str(rest);
                    }
                    None => buf.push_str(&w),
                }
            } else {
                buf.push_str(&w);
            }
        };
        for ch in text.chars() {
            if ch.is_whitespace() {
                flush_word(&mut word, &mut buf, &mut out);
                buf.push(ch);
            } else {
                word.push(ch);
            }
        }
        flush_word(&mut word, &mut buf, &mut out);
        if !buf.is_empty() {
            out.push(Seg::Text(buf, st));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styles(s: &str) -> Vec<(String, bool, bool, bool)> {
        parse_inline(s).into_iter().map(|(t, st)| (t, st.bold, st.italic, st.code)).collect()
    }

    #[test]
    fn inline_styles() {
        assert_eq!(
            styles("hi **bold** and *it* `x*y`"),
            vec![
                ("hi ".into(), false, false, false),
                ("bold".into(), true, false, false),
                (" and ".into(), false, false, false),
                ("it".into(), false, true, false),
                (" ".into(), false, false, false),
                ("x*y".into(), false, false, true),
            ]
        );
        // unmatched markers stay literal; 2 * 3 is not italics
        assert_eq!(styles("2 * 3 = 6"), vec![("2 * 3 = 6".into(), false, false, false)]);
        assert_eq!(styles("ภาษาไทย **ตัวหนา**")[1], ("ตัวหนา".into(), true, false, false));
    }

    #[test]
    fn mention_detection() {
        assert!(mentions("hey @Alice!", "alice"));
        assert!(mentions("@everyone meeting", "bob"));
        assert!(!mentions("hey @alice2", "alice"));
        assert!(!mentions("email alice@x.com", "bob"));
        assert!(mentions("สวัสดี @บ็อบ", "บ็อบ"));
    }

    #[test]
    fn links_and_mentions_split() {
        let users: HashMap<String, (UserId, String)> = [("bob".to_string(), (2, "Bob".to_string()))].into();
        let ctx = MentionCtx { users: &users, my_id: 1 };
        let segs = linkify(parse_inline("see https://x.io @bob, ok"), &ctx);
        assert!(matches!(&segs[1], Seg::Link(u) if u == "https://x.io"));
        assert!(matches!(&segs[3], Seg::Mention { user: Some(2), me: false, .. }));
        assert!(matches!(&segs[4], Seg::Text(t, _) if t == ", ok"));
    }
}
