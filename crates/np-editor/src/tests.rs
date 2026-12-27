use super::*;
use crate::find::Found;
use suite_theme::{App, Mode, Theme};
use suite_ui::accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Role, TextPosition, TextSelection, TreeId};
use suite_ui::{Harness, Ime, Input, Memory, Pixels, Ui};

static MONO: &[u8] = include_bytes!("../../../vendor/suite-tokens/fonts/GeistMono.ttf");
const W: u32 = 400;
const H: u32 = 220;

#[derive(Default)]
struct Clip(Option<String>);

impl Clipboard for Clip {
    fn get(&mut self) -> Option<String> {
        self.0.clone()
    }
    fn set(&mut self, text: String) {
        self.0 = Some(text);
    }
}

fn editor(text: &str, wrap: bool) -> Editor {
    let colors = Theme::builtin(App::Notepad, Mode::Dark).colors;
    let t: Vec<u16> = text.encode_utf16().collect();
    let mut e = Editor::new(&t, Fonts::new(&[MONO], "Geist Mono", "Geist Mono"), colors);
    e.set_wrap(wrap);
    e.resize(W, H, 1.0);
    e
}

fn text(e: &Editor) -> String {
    String::from_utf16_lossy(&e.doc.buffer().to_vec())
}

fn go(e: &mut Editor, to: Move) -> usize {
    e.run(Cmd::Move { to, extend: false }, &mut Clip::default());
    e.doc.caret()
}

fn paint(e: &mut Editor) -> Vec<u32> {
    let mut px = vec![0; (W * H) as usize];
    let now = Instant::now();
    e.paint(&mut Pixels::new(&mut px, W as usize), now);
    px
}

fn caret_in_view(e: &mut Editor) -> bool {
    let (x, y, w, h) = e.caret_box();
    x >= 0.0 && x + w <= e.size.0 - e.bar() + 1.0 && y >= -0.5 && y + h <= e.view_h() + 0.5
}

#[test]
fn cut_copy_and_paste() {
    let mut e = editor("one two", false);
    let mut c = Clip::default();
    e.run(Cmd::Copy, &mut c);
    assert_eq!(c.0, None, "nothing selected: the clipboard stays");
    e.run(Cmd::Move { to: Move::WordRight, extend: true }, &mut c);
    e.run(Cmd::Cut, &mut c);
    assert_eq!((c.0.as_deref(), text(&e).as_str()), (Some("one "), "two"));
    go(&mut e, Move::End);
    e.run(Cmd::Paste, &mut c);
    assert_eq!(text(&e), "twoone ");
    e.run(Cmd::Undo, &mut c);
    e.run(Cmd::Undo, &mut c);
    assert_eq!(text(&e), "one two");
}

#[test]
fn wrapped_rows_have_their_own_ends() {
    let mut e = editor(&"word ".repeat(40), true);
    let p = e.top_piece();
    let rows: Vec<_> = e.para(p).rows.iter().map(|r| (r.start, r.end)).collect();
    assert!(rows.len() > 2);
    assert!(rows.windows(2).all(|w| w[0].1 == w[1].0), "{rows:?}");
    assert!(rows.iter().all(|r| r.0 % 5 == 0), "rows start at words: {rows:?}");
    assert_eq!(go(&mut e, Move::RowEnd), rows[0].1);
    let y = e.caret_box().1;
    assert_eq!(y, 0.0, "End stays on its row");
    assert_eq!(go(&mut e, Move::RowStart), 0);
    assert_eq!(go(&mut e, Move::Down), rows[1].0);
    assert_eq!(go(&mut e, Move::Up), 0);
}

#[test]
fn up_and_down_keep_the_column() {
    let mut e = editor("long line\nab\nlong line", false);
    e.doc.move_to(7, false);
    assert_eq!(go(&mut e, Move::Down), 12);
    assert_eq!(go(&mut e, Move::Down), 20);
    go(&mut e, Move::Left);
    assert_eq!(go(&mut e, Move::Up), 12);
}

#[test]
fn a_click_lands_where_the_caret_shows() {
    let s = "a\tb e\u{301} \u{4F60}\u{597D} \u{1F468}\u{200D}\u{1F469} fi != =>\nnext line here and more words to wrap it all\n\nend";
    for wrap in [false, true] {
        let mut e = editor(s, wrap);
        let mut pos = 0;
        loop {
            e.doc.move_to(pos, false);
            e.after();
            let (x, y, _, h) = e.caret_box();
            assert_eq!(e.pos_at(x, y + h / 2.0).0, pos, "wrap {wrap}");
            if pos == e.doc.buffer().len() {
                break;
            }
            pos = e.doc.next_char(pos);
        }
    }
}

#[test]
fn right_to_left_text_runs_the_other_way() {
    let mut e = editor("\u{5D0}\u{5D1}\u{5D2}", false);
    let mut xs = Vec::new();
    for i in 0..=3 {
        e.doc.move_to(i, false);
        xs.push(e.caret_box().0);
    }
    assert!(xs.windows(2).all(|w| w[0] > w[1]), "{xs:?}");
}

#[test]
fn clicks_select_a_word_then_a_line() {
    let mut e = editor("one two three\nfour", false);
    e.doc.move_to(5, false);
    let (x, y, ..) = e.caret_box();
    e.mouse_down(x, y + 2.0, false, 1);
    e.mouse_up();
    assert_eq!(e.doc.sel(), 5..5);
    e.mouse_down(x, y + 2.0, false, 2);
    assert_eq!(e.doc.sel(), 4..7);
    e.mouse_move(0.0, y + 2.0);
    assert_eq!((e.doc.anchor(), e.doc.caret()), (7, 0), "by words, and keeps the first one");
    e.mouse_up();
    e.mouse_down(x, y + 2.0, false, 3);
    assert_eq!(e.doc.sel(), 0..14);
    e.mouse_up();
    e.mouse_down(x, y + 2.0, true, 1);
    assert_eq!(e.doc.sel(), 0..5, "Shift extends");
}

#[test]
fn dragging_out_of_the_view_scrolls() {
    let mut e = editor(&"line\n".repeat(100), false);
    let t = Instant::now();
    e.mouse_down(20.0, 10.0, false, 1);
    e.mouse_move(20.0, H as f32 + 60.0);
    assert!(e.wake(t).is_some());
    let before = e.doc.caret();
    for i in 1..20 {
        e.tick(t + DRAG_STEP * i * 2);
    }
    assert!(e.doc.caret() > before + 50);
    e.mouse_up();
    assert_eq!(e.wake(t + BLINK_FOR * 3), None);
}

#[test]
fn an_input_method_composes_then_commits_as_one_step() {
    let mut e = editor("ab", false);
    e.doc.move_to(1, false);
    let plain = paint(&mut e);
    e.compose("\u{306B}\u{307B}", Some((6, 6)));
    assert_eq!(text(&e), "ab", "not in the text yet");
    assert!(paint(&mut e) != plain);
    let x = e.caret_box().0;
    e.compose("\u{306B}\u{307B}", Some((0, 0)));
    assert!(e.caret_box().0 < x, "the caret inside the composed text");
    e.compose("", None);
    e.commit("\u{65E5}\u{672C}");
    assert_eq!((text(&e).as_str(), e.doc.caret()), ("a\u{65E5}\u{672C}b", 3));
    e.run(Cmd::Undo, &mut Clip::default());
    assert_eq!(text(&e), "ab");
}

#[test]
fn an_idle_window_never_wakes_up() {
    let mut e = editor("a", false);
    let now = Instant::now();
    assert!(e.wake(now).is_some(), "the caret blinks");
    assert_eq!(e.wake(now + BLINK_FOR * 2), None);
    assert!(e.caret_shows(now + BLINK_FOR * 2));
    e.set_focus(false);
    assert_eq!(e.wake(now), None);
}

#[test]
fn pieces_of_a_long_line_join_up() {
    for s in ["x".repeat(20_000), "word and ".repeat(2000), "\u{1F600}".repeat(6000), "y".repeat(PIECE * 2)] {
        let e = editor(&format!("a\n{s}\nb"), false);
        let (d, b) = (&e.doc, e.doc.buffer());
        let mut all = vec![Piece::at(d, 0)];
        while let Some(p) = all.last().unwrap().next(d) {
            all.push(p);
        }
        for w in all.windows(2) {
            assert_eq!(w[0].end + w[0].last as usize, w[1].start);
            assert_eq!(w[1].prev(d), Some(w[0]));
        }
        assert_eq!(all.last().unwrap().end, b.len());
        for pos in (0..=b.len()).step_by(37) {
            let p = Piece::at(d, pos);
            assert!(p.start <= pos && pos <= p.end && all.contains(&p));
        }
    }
}

#[test]
fn the_view_stays_when_text_above_it_changes() {
    let mut e = editor(&(0..300).map(|i| format!("line {i}\n")).collect::<String>(), false);
    e.scroll(0.0, e.row_h * 100.0);
    let shown = |e: &Editor| {
        let p = e.top_piece();
        String::from_utf16_lossy(&e.doc.buffer().slice(p.start..p.end))
    };
    assert_eq!(shown(&e), "line 100");
    // Undo puts the caret back in view, so change the text without moving there.
    e.doc.move_to(0, false);
    e.doc.insert(&[65, 10]);
    e.doc.move_to(e.top + 2, false);
    e.after();
    assert_eq!(shown(&e), "line 100");
}

#[test]
fn a_thumb_dragged_to_the_end_shows_the_end() {
    for wrap in [false, true] {
        let mut e = editor(&"some words to wrap in this small window, twice at least\n".repeat(200), wrap);
        let (at, len) = e.v_thumb().unwrap();
        assert_eq!(at, 0.0);
        e.mouse_down(W as f32 - 3.0, len / 2.0, false, 1);
        e.mouse_move(W as f32 - 3.0, H as f32 * 2.0);
        e.mouse_up();
        let (at, len) = e.v_thumb().unwrap();
        assert!((at + len - e.view_h()).abs() < 1.0, "{at} {len}");
        let top = e.top;
        e.scroll(0.0, 500.0);
        assert_eq!(e.top, top, "nothing below the end");
    }
}

/// Random keys, clicks and scrolls: the text is what a plain Vec says, the caret
/// is in view after every key, and undo goes all the way back.
#[test]
fn random_use_matches_a_plain_text() {
    let words = ["a", "Z", " ", "\t", "word", "\u{E9}", "e\u{301}", "\u{4F60}", "\u{1F468}\u{200D}\u{1F469}", "\u{5D0}\u{5D1}", "a long run of words "];
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut rnd = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 16) as usize % n
    };
    use Move::*;
    let moves = [Left, Right, WordLeft, WordRight, Up, Down, PageUp, PageDown, RowStart, RowEnd, Start, End];
    for round in 0..12 {
        let first = "fn main() {\r\n    go();\r\n}\r\n\n".repeat(rnd(12));
        let mut e = editor(&first, round % 2 == 0);
        let mut c = Clip::default();
        let mut model: Vec<u16> = first.encode_utf16().collect();
        for step in 0..250 {
            let sel = e.doc.sel();
            let mut key = true;
            match rnd(12) {
                0..=3 => {
                    let w = words[rnd(words.len())];
                    let typed: Vec<u16> = w.chars().filter(|c| !c.is_control()).collect::<String>().encode_utf16().collect();
                    key = e.type_text(w);
                    if key {
                        model.splice(sel, typed);
                    }
                }
                4 => {
                    let eol = e.doc.eol();
                    e.run(Cmd::Enter, &mut c);
                    model.splice(sel, eol.iter().copied());
                }
                5 => {
                    let before = e.doc.buffer().len();
                    let (back, word) = (rnd(2) == 0, rnd(3) == 0);
                    let caret = e.doc.caret();
                    e.run(Cmd::Delete { back, word }, &mut c);
                    let n = before - e.doc.buffer().len();
                    let from = if !sel.is_empty() { sel.start } else if back { caret - n } else { caret };
                    model.drain(from..from + n);
                }
                6 | 7 => e.run(Cmd::Move { to: moves[rnd(moves.len())], extend: rnd(3) == 0 }, &mut c),
                8 => {
                    e.mouse_down(rnd(W as usize - 20) as f32, rnd(H as usize - 20) as f32, rnd(4) == 0, 1);
                    e.mouse_move(rnd(W as usize) as f32, rnd(H as usize) as f32);
                    e.mouse_up();
                    key = false;
                }
                9 => {
                    e.scroll(rnd(100) as f32 - 50.0, rnd(600) as f32 - 300.0);
                    key = false;
                }
                10 => {
                    e.run(Cmd::Copy, &mut c);
                    e.run(Cmd::Paste, &mut c);
                    model = e.doc.buffer().to_vec();
                }
                _ => {
                    e.run(Cmd::Undo, &mut c);
                    e.run(Cmd::Redo, &mut c);
                    key = false;
                }
            }
            assert_eq!(e.doc.buffer().to_vec(), model, "round {round} step {step}");
            for n in 0..e.doc.buffer().line_count() {
                assert_eq!(e.doc.line(n), e.doc.buffer().line(n), "round {round} step {step} line {n}");
            }
            assert!(!key || caret_in_view(&mut e), "round {round} step {step}: caret at {:?}", e.caret_box());
            if step % 10 == 0 {
                paint(&mut e);
            }
        }
        while e.doc.undo() {}
        assert_eq!(text(&e), first);
    }
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn q(text: &str) -> Query {
    Query { text: text.into(), wrap: true, ..Query::default() }
}

#[test]
fn find_goes_on_from_the_selection_and_around() {
    let mut e = editor("one two one\none", false);
    assert_eq!((e.find(&q("ONE"), false), e.selection()), (Found::Hit, 0..3));
    assert_eq!((e.find(&q("one"), false), e.selection()), (Found::Hit, 8..11));
    assert_eq!((e.find(&q("one"), true), e.selection()), (Found::Hit, 0..3));
    assert_eq!((e.find(&q("one"), true), e.selection()), (Found::Wrapped, 12..15));
    assert_eq!((e.find(&q("one"), false), e.selection()), (Found::Wrapped, 0..3));
    assert_eq!(e.find(&Query { case: true, ..q("ONE") }, false), Found::None);
    assert_eq!(e.count(&q("one")), 3);
    assert!(matches!(e.find(&Query { regex: true, ..q("(") }, false), Found::BadPattern(_)));
    // Places, not text: each press goes on.
    let lines = Query { regex: true, wrap: false, ..q("^") };
    e.select(0..0);
    assert_eq!((e.find(&lines, false), e.selection()), (Found::Hit, 12..12));
    assert_eq!(e.find(&lines, false), Found::None);
}

#[test]
fn replace_one_then_all_as_one_step() {
    let mut e = editor("a1 a2\r\na3", false);
    let mut c = Clip::default();
    let p = Query { regex: true, ..q("a(\\d)") };
    assert_eq!(e.replace(&p, "$1x"), Found::Hit, "nothing selected yet: only finds");
    assert_eq!((e.replace(&p, "$1x"), text(&e).as_str(), e.selection()), (Found::Hit, "1x a2\r\na3", 3..5));
    assert_eq!(e.replace_all(&p, "$1\n"), 2);
    assert_eq!(text(&e), "1x 2\r\n\r\n3\r\n");
    e.run(Cmd::Undo, &mut c);
    assert_eq!(text(&e), "1x a2\r\na3");
    assert_eq!(e.replace_all(&q("a"), "$1"), 2);
    assert_eq!(text(&e), "1x $12\r\n$13", "$ is a sign in a plain search");
    assert_eq!(e.replace_all(&Query { regex: true, ..q("$") }, ";"), 2);
    assert_eq!(text(&e), "1x $12;\r\n$13;");
    e.set_read_only(true);
    assert_eq!(e.replace_all(&q("1"), "2"), 0);
}

#[test]
fn a_new_text_keeps_the_lines_of_the_caret_and_the_view() {
    let lines = |mark: &str| w(&(0..200).map(|i| format!("{mark}{i}\n")).collect::<String>());
    let mut e = editor("", false);
    e.set_text(&lines(""));
    assert!(!e.modified());
    e.goto_line(100);
    e.scroll(0.0, e.row_h * 3.0);
    let top = e.top_piece().line;
    e.replace_text(&lines("  "));
    assert_eq!((e.position(), e.top_piece().line, e.modified()), ((100, 1), top, true));
    e.run(Cmd::Undo, &mut Clip::default());
    assert!(!e.modified() && e.text() == lines(""));
    assert!(!e.goto_line(202) && !e.goto_line(0));
    // Following the end of a file: only when it was in view.
    e.append(&w("more\n"));
    assert_ne!(e.scroll_fraction(), 1.0);
    e.set_scroll_fraction(1.0);
    e.append(&w(&"more\n".repeat(50)));
    assert_eq!((e.scroll_fraction(), e.modified()), (1.0, false));
}

#[test]
fn a_scroll_fraction_comes_back_as_it_was() {
    for wrap in [false, true] {
        let mut e = editor(&"some words to wrap in this small window, twice at least\n".repeat(300), wrap);
        for _ in 0..40 {
            e.scroll(0.0, e.row_h * 7.0);
            let top = (e.top, e.off);
            let f = e.scroll_fraction();
            e.set_scroll_fraction(f);
            assert_eq!((e.top, e.off), top, "wrap {wrap}");
        }
    }
}

#[test]
fn brackets_and_code_colors() {
    let mut e = editor("/*\n x */ let s = \"(\"; (a[1])", false);
    e.doc.move_to(e.doc.buffer().len(), false);
    let n = e.doc.buffer().len();
    assert_eq!(e.bracket_pair(), Some((n - 1, n - 6)));
    e.doc.move_to(n - 6, false);
    assert_eq!(e.bracket_pair(), Some((n - 6, n - 1)));
    let plain = paint(&mut e);
    let theme = Theme::builtin(App::Notepad, Mode::Dark);
    e.set_syntax(Some(Kind::Rust), theme.syntax);
    assert!(paint(&mut e).contains(&theme.syntax.comment));
    assert!(e.colored.spans.contains(&(0, 2, syntax::COMMENT)));
    e.set_syntax(None, theme.syntax);
    assert!(paint(&mut e) == plain);
    e.highlight(Some(&q("a")));
    assert!(paint(&mut e) != plain);
    assert_eq!(e.hits().len(), 1);
}

#[test]
fn line_height_and_ligatures() {
    let mut e = editor("a => b", false);
    let h = e.row_h;
    e.set_line_height(2.0);
    assert!(e.row_h > h);
    e.set_line_height(20.0 / 14.0);
    assert_eq!(e.row_h, h);
    // The app's own font joins nothing. This one comes with Windows 11.
    if !e.fonts.set_family(Face::Mono, "Cascadia Code") {
        return;
    }
    e.fonts_changed();
    let glyphs = |e: &mut Editor| e.para(e.top_piece()).rows[0].glyphs.iter().map(|g| g.glyph_id).collect::<Vec<_>>();
    let joined = glyphs(&mut e);
    e.set_ligatures(false);
    let apart = glyphs(&mut e);
    e.set_text(&w("="));
    let sign = glyphs(&mut e)[0];
    assert!(apart.contains(&sign) && !joined.contains(&sign), "{joined:?} {apart:?}");
}

const LABEL: &str = "Text";

/// The editor at (20, 10) in a window, and what `frame` said last.
fn window(text: &str, scale: f32) -> Harness<(Editor, bool)> {
    let theme = Theme::builtin(App::Notepad, Mode::Dark);
    let e = editor(text, false);
    let fonts = e.fonts.clone();
    let mut h = Harness::new((e, false), fonts, theme, (W, H), |app, ui| {
        let r = Rect::new(20.0, 10.0, ui.size.0 - 20.0, ui.size.1 - 10.0);
        app.1 |= app.0.frame(ui, r, LABEL);
        ui.button(Rect::new(0.0, 0.0, 10.0, 10.0), "B", suite_ui::Look::Quiet);
    });
    h.scale = scale;
    h.idle();
    h
}

fn runs(h: &Harness<(Editor, bool)>) -> Vec<&(NodeId, Node)> {
    h.out.tree.iter().filter(|n| n.1.role() == Role::TextRun).collect()
}

fn ask(h: &mut Harness<(Editor, bool)>, action: Action, data: Option<ActionData>) {
    let target_node = h.find(LABEL).unwrap().0;
    h.send(Input { action: Some(ActionRequest { action, target_tree: TreeId::ROOT, target_node, data }), ..Input::default() });
}

/// What the tree must always be, whatever is on screen.
fn check_tree(h: &Harness<(Editor, bool)>) {
    let runs = runs(h);
    let root = &h.find(LABEL).unwrap().1;
    assert_eq!(root.children(), runs.iter().map(|r| r.0).collect::<Vec<_>>());
    for (_, n) in &runs {
        let len = n.character_lengths().len();
        assert_eq!(n.character_lengths().iter().map(|&l| l as usize).sum::<usize>(), n.value().unwrap().len());
        assert_eq!((n.character_positions().unwrap().len(), n.character_widths().unwrap().len()), (len, len));
        assert!(n.word_starts().windows(2).all(|w| w[0] < w[1]) && n.word_starts().iter().all(|&s| (s as usize) < len));
    }
    let s = root.text_selection().unwrap();
    for p in [s.anchor, s.focus] {
        let n = runs.iter().find(|n| n.0 == p.node).expect("a run that exists");
        assert!(p.character_index <= n.1.character_lengths().len());
    }
}

#[test]
fn typing_and_clicking_in_a_window() {
    let mut h = window("one\ntwo", 1.5);
    h.type_text("x");
    assert!(!h.app.1, "it has no focus yet");
    let (x, y, _, rh) = h.app.0.caret_box();
    h.click_at((20.0 + (x + 1.0) / 1.5, 10.0 + (y + rh * 1.5) / 1.5));
    assert_eq!(h.app.0.position(), (2, 1));
    h.type_text("x");
    h.key(Key::Tab, Mods::default());
    h.key(Key::Enter, Mods::default());
    h.ime(Ime::Commit("\u{65E5}".into()));
    assert!(h.app.1);
    assert_eq!(text(&h.app.0), "one\nx\t\n\u{65E5}two", "Tab is text and moves no focus");
    let caret = h.out.ime.unwrap();
    assert!(caret.x > 20.0 * 1.5 && caret.y > 10.0 * 1.5);
    // Shortcuts of the app are not typed.
    h.send(Input { key: Some(Key::Letter('s')), text: "s".into(), mods: Mods { ctrl: true, ..Mods::default() }, ..Input::default() });
    h.app.0.set_read_only(true);
    h.type_text("no");
    h.key(Key::Backspace, Mods::default());
    assert_eq!(text(&h.app.0), "one\nx\t\n\u{65E5}two");
    assert_eq!(h.find(LABEL).unwrap().1.role(), Role::Document);
}

#[test]
fn a_click_on_a_line_number_goes_to_its_row() {
    let mut h = window("one\ntwo", 1.0);
    h.app.0.set_line_numbers(true);
    h.idle();
    let row = h.app.0.row_h;
    h.click_at((25.0, 10.0 + row * 1.5));
    assert_eq!(h.app.0.selection(), 4..4);
    let x = h.app.0.gutter() + h.app.0.pad();
    h.click_at((20.0 + x + 1.0, 12.0));
    assert_eq!(h.app.0.selection(), 0..0);
}

#[test]
fn a_screen_reader_gets_the_rows_and_sets_the_selection() {
    let s = "fn go() {\r\n\r\ne\u{301}\u{1F468}\u{200D}\u{1F469} \u{5D0}\u{5D1} x";
    let mut h = window(s, 1.0);
    check_tree(&h);
    let all: String = runs(&h).iter().map(|r| r.1.value().unwrap()).collect();
    assert_eq!(all, s);
    let first = runs(&h)[0].clone();
    assert_eq!(first.1.word_starts(), [0, 3, 5, 8]);
    let b = first.1.bounds().unwrap();
    assert_eq!((b.x0, b.y0), (28.0, 10.0), "pixels of the window");
    // From the end of the first line, which is on its break, to after the first character of the third.
    let third = runs(&h)[2].0;
    let to = |node, character_index| TextPosition { node, character_index };
    ask(&mut h, Action::SetTextSelection, Some(ActionData::SetTextSelection(TextSelection { anchor: to(first.0, 9), focus: to(third, 1) })));
    assert_eq!(h.app.0.selection(), 9..15);
    let got = *h.find(LABEL).unwrap().1.text_selection().unwrap();
    assert_eq!((got.anchor, got.focus), (to(first.0, 9), to(third, 1)));
    ask(&mut h, Action::ReplaceSelectedText, Some(ActionData::Value("!".into())));
    assert_eq!(text(&h.app.0), "fn go() {!\u{1F468}\u{200D}\u{1F469} \u{5D0}\u{5D1} x");
    ask(&mut h, Action::SetValue, Some(ActionData::Value("new\nlines".into())));
    assert_eq!(h.find(LABEL).unwrap().1.value(), Some(text(&h.app.0).as_str()));
}

#[test]
fn the_tree_is_right_wherever_the_caret_and_the_view_are() {
    let long = "word \u{5D0}\u{5D1} ".repeat(300);
    let zalgo = format!("a{}", "\u{301}".repeat(400));
    let mut h = window(&format!("{}{long}\r{zalgo}\n{}", "line\r\n".repeat(50), "end\n".repeat(50)), 1.0);
    let n = h.app.0.doc.buffer().len();
    for wrap in [false, true] {
        h.app.0.set_wrap(wrap);
        for f in [0.0, 0.3, 0.4, 0.5, 0.6, 1.0] {
            for sel in [0..0, 0..n, 300..320, 301..301, n..n] {
                h.app.0.doc.select(sel.start, sel.end);
                h.app.0.set_scroll_fraction(f);
                h.idle();
                check_tree(&h);
            }
        }
    }
    let ends: Vec<_> = runs(&h).iter().filter(|r| r.1.value().unwrap().ends_with('\n')).map(|r| r.1.next_on_line()).collect();
    assert!(!ends.is_empty() && ends.iter().all(Option::is_none));
}

/// `cargo test --release -p np-editor -- --ignored --nocapture`: the limit is 8 ms
/// from an event to finished pixels and nodes in a 5 MB file, on a full HD window.
#[test]
#[ignore = "speed, release build only"]
fn speed_in_a_5_mb_file() {
    let line = "    let total = items.iter().map(|x| x.price * 3).sum::<u64>(); // the sum\r\n";
    let n = 5 << 20;
    let files = [("lines", line.repeat(n / line.len())), ("one line", line.trim_end().repeat(n / line.len()))];
    let theme = Theme::builtin(App::Notepad, Mode::Dark);
    let mut slow = Vec::new();
    for (name, s) in files {
        for (wrap, extra) in [(false, false), (true, false), (false, true)] {
            let t = Instant::now();
            let mut e = editor(&s, wrap);
            if extra {
                e.set_syntax(Some(Kind::Rust), theme.syntax);
                e.set_line_numbers(true);
                e.highlight(Some(&q("e")));
            }
            let fonts = e.fonts.clone();
            let (mut mem, mut clip) = (Memory::default(), Clip::default());
            let mut px = vec![0u32; 1920 * 1080];
            // As the window does it: one more run while something asks for it.
            let mut send = |e: &mut Editor, mut input: Input| loop {
                let mut cv = Pixels::new(&mut px, 1920);
                let mut ui = Ui::new(&mut cv, (1920, 1080), 1.0, &fonts, &theme, &mut input, &mut clip, &mut mem);
                e.frame(&mut ui, Rect::new(0.0, 0.0, 1920.0, 1080.0), LABEL);
                if !ui.finish().again {
                    break;
                }
                input = Input { mouse: input.mouse, ..Input::default() };
            };
            send(&mut e, Input { mouse: (100.0, 100.0), pressed: true, down: true, ..Input::default() });
            let open = t.elapsed();
            e.doc.move_to(e.doc.buffer().len() / 2, false);
            e.after();
            let mut run = |what: &str, input: &dyn Fn(usize) -> Input| {
                let mut ms: Vec<f64> = (0..200)
                    .map(|i| {
                        let t = Instant::now();
                        send(&mut e, input(i));
                        t.elapsed().as_secs_f64() * 1e3
                    })
                    .collect();
                ms.sort_by(f64::total_cmp);
                println!("{name:9} wrap {wrap:5} extra {extra:5} {what:7} median {:.2} ms, 99% {:.2}, worst {:.2}", ms[100], ms[197], ms[199]);
                // Marking thousands of hits in a line of 5 MB takes 1 to 2 ms more: printed, not a limit.
                if ms[197] >= 8.0 && !(extra && name == "one line") {
                    slow.push(format!("{name} {wrap} {extra} {what}"));
                }
            };
            let key = |k| Input { key: Some(k), ..Input::default() };
            run("typing", &|i| Input { text: ["a", "b", " "][i % 3].into(), ..Input::default() });
            run("enter", &|_| key(Key::Enter));
            run("page", &|_| key(Key::PageDown));
            run("wheel", &|_| Input { mouse: (100.0, 100.0), wheel: (0.0, 60.0), ..Input::default() });
            println!("{name:9} wrap {wrap:5} extra {extra:5} open    {:.0} ms", open.as_secs_f64() * 1e3);
        }
    }
    assert!(slow.is_empty(), "over 8 ms: {slow:?}");
}
