use super::*;
use crate::option::{all_options, find_option};

fn parse(text: &str) -> Config {
    parse_in(text, Path::new(""))
}

fn problems(c: &Config) -> Vec<String> {
    c.problems.borrow().clone()
}

fn temporary(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("voidtile-test-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn defaults() {
    let c = parse(DEFAULT);
    assert_eq!(problems(&c), Vec::<String>::new());
    assert_eq!((c.gaps_in, c.share, c.active, c.clock.as_str(), c.left.len(), c.binds.len(), c.grabs.len()), (8, 0.68, 0xff9a4c, "%H:%M", 3, 64, 2));
    let b = &c.binds[4];
    assert_eq!((b.mods, b.key, b.action, b.more.as_str()), (7, 0x25, "movewindow", "l"));
    let empty = parse("");
    assert_eq!((empty.gaps_in, empty.binds.len()), (8, 11));
    assert!(DEFAULT.lines().count() <= 50, "the file for the user should stay short");
}

/// What the user says goes before the usual shortcuts, wherever it stands.
#[test]
fn shortcuts() {
    let (usual, mine) = ("source = builtin:shortcuts\n", "bind = SUPER, Q, reload\n");
    for text in [format!("{usual}{mine}"), format!("{mine}{usual}"), format!("{usual}unbind = SUPER, Q\n{mine}")] {
        let c = parse(&text);
        let found: Vec<_> = c.binds.iter().filter(|b| b.mods == 8 && b.key == 'Q' as u32).map(|b| b.action).collect();
        assert_eq!(found, ["reload"], "{text}");
    }
    let c = parse(&format!("$mod = SUPER ALT\n{usual}"));
    assert_eq!(c.binds.iter().filter(|b| b.action == "settings").map(|b| b.mods).collect::<Vec<_>>(), [9]);
}

#[test]
fn mistakes() {
    for (text, want) in [
        ("general {\n gaps_in = many\n}", "line 2: gaps_in must be a whole number"),
        ("general {\n gap = 3\n}", "line 2: general has no setting called \"gap\""),
        ("general {\n border = maybe\n}", "true or false"),
        ("bar {\n position = middle\n}", "must be one of: bottom"),
        ("bar {\n left = clock, weather\n}", "doesn't know \"weather\""),
        ("general {\n gaps_in = 3", "never closed"),
        ("}", "closes nothing"),
        ("hello", "name = value"),
        ("bind = CTRL, nokey, killactive", "the key"),
        ("bind = CTRL, , killactive", "the key"),
        ("bind = HYPER, Q, killactive", "the modifier"),
        ("bind = CTRL, Q, explode", "the action"),
        ("bind = CTRL, Q, movefocus, x", "can't use \"x\""),
        ("bind = CTRL", "the key"),
        ("windowrule = hug, exe:a.exe", "ignore, float or workspace"),
        ("windowrule = workspace 12, exe:a.exe", "can't use \"12\" as a workspace"),
        ("windowrule = workspace 2, a.exe", "must end with"),
        ("on = rain, pause", "doesn't know \"rain\", only openwindow"),
        ("on = openwindow", "the action"),
        ("on = openwindow 3, pause", "can't use \"3\" after openwindow"),
        ("on = workspace exe:a.exe, pause", "can't use"),
        ("on = quit, panel, nowhere", "there is no panel"),
        ("bind = CTRL, Q, focuswindow, firefox", "can't use \"firefox\""),
        ("windowrule = float, a.exe", "must end with"),
        ("general {\n col.active_border = red\n}", "must be a colour"),
        ("part = start", "outside of a section"),
    ] {
        let all = problems(&parse(text));
        assert!(all.len() == 1 && all[0].contains(want), "{text:?} gave {all:?}, wanted {want:?}");
    }
}

#[test]
fn hooks_and_more() {
    let c = parse("on = openwindow exe:Discord.exe, movetoworkspacesilent, 3\non = movewindow special:chat, run, a.cmd x, y\non = colors light, panel, start");
    assert_eq!(problems(&c), Vec::<String>::new());
    let all: Vec<_> = c.hooks.iter().map(|one| (one.event, one.which.exe.as_str(), one.value.as_str(), one.act.action, one.act.more.as_str())).collect();
    let want = [
        ("openwindow", "discord.exe", "", "movetoworkspacesilent", "3"),
        ("movewindow", "", "special:chat", "run", "a.cmd x, y"),
        ("colors", "", "light", "panel", "start"),
    ];
    assert_eq!(all, want);
    let c = parse("windowrule = workspace 3, exe:A.exe\nwindowrule = workspace special:chat silent, title:b\nwindowrule = float, exe:a.exe");
    assert_eq!((problems(&c).len(), c.rules.len()), (0, 1));
    assert_eq!(c.lives.iter().map(|one| (one.workspace.as_str(), one.silent)).collect::<Vec<_>>(), [("3", false), ("special:chat", true)]);
    let now = |text: &str, name: &str| parse_for(text, Path::new(""), name).1;
    assert_eq!(now("", "general:gaps_in").as_deref(), Some("8"));
    assert_eq!(now("$a = 3\ngeneral {\n gaps_in = $a\n}\ngeneral {\n gaps_in = 4 # b\n}", "general:gaps_in").as_deref(), Some("4"));
    assert_eq!(now("item x {\n text = y\n}", "item x:text").as_deref(), Some("y"));
    assert_eq!((now("", "general:nothing"), now("", "")), (None, None));
}

#[test]
fn changing_a_value_keeps_the_rest() {
    let mut text = change(STANDARD, "general", "gaps_in", "24");
    text = change(&text, "bar", "size", "50");
    text = change(&text, "bar", "position", "top");
    let c = parse(&text);
    assert_eq!((c.gaps_in, c.size, c.position, problems(&c).len()), (24, 50, "top", 0));
    assert!(text.contains("gaps_in = 24                         # between windows\n"), "the comment moved or vanished");
    assert_eq!(text.lines().count(), STANDARD.lines().count());
    for start in ["", "general {\n    border = true\n}\n"] {
        assert_eq!(parse(&change(start, "general", "gaps_in", "3")).gaps_in, 3);
    }
}

/// The settings window has the last word, also if another file is read after
/// what it changes.
#[test]
fn changing_counts() {
    let folder = temporary("change");
    std::fs::write(folder.join("look.conf"), "general {\n    gaps_in = 7\n}\n").unwrap();
    let option = find_option("general.gaps_in").unwrap();
    let mut text = format!("{DEFAULT}\nsource = look.conf\n");
    for value in ["11", "12", "13"] {
        text = change_for(&text, &folder, option, value);
        assert_eq!((option.now)(&parse_in(&text, &folder)), value);
    }
    assert_eq!(text.matches("gaps_in =").count(), 2, "it piles up");
    std::fs::remove_dir_all(folder).unwrap();
}

/// Files can be split up, and a mistake says in which one it is.
#[test]
fn more_files() {
    let folder = temporary("include");
    std::fs::write(folder.join("more.conf"), "$gap = 33\ngeneral {\n gaps_in = $gap\n border = maybe\n}").unwrap();
    std::fs::write(folder.join("loop.conf"), "source = loop.conf").unwrap();
    let c = parse_in("source = more.conf", &folder);
    assert_eq!((c.gaps_in, c.files.len()), (33, 1));
    assert!(problems(&c)[0].starts_with("more.conf line 4"));
    assert_eq!(c.wrong_file(), Some(folder.join("more.conf").as_path()));
    assert_eq!(problems(&parse_in("source = loop.conf", &folder)).len(), 1);
    std::fs::remove_dir_all(folder).unwrap();
}

/// Ours are there until the user has something else for it.
#[test]
fn own_parts() {
    let has = |c: &Config, mods, key| c.binds.iter().find(|b| (b.mods, b.key) == (mods, key)).map_or(String::new(), |b| format!("{} {}", b.action, b.more));
    let c = parse("");
    assert_eq!((has(&c, 1, 9).as_str(), has(&c, 0, 0x5B).as_str()), ("switch next", "panel start"));
    assert!(c.panels["volume"].volume && c.panels["notes"].message);
    let c = parse("general {\n replace = switcher\n}");
    assert!(c.binds.len() == 3 && !c.panels["volume"].volume && !c.panels["notes"].message && c.replaced() == "switcher");
    assert_eq!(parse("general {\n replace = none\n}").binds.len(), 0);
    let c = parse(
        "panel start {\n width = 700\n}\npanel quick {\n width = 300\n row = clock\n edge = top\n}\npanel mine {\n open_on_volume = true\n row = clock\n}",
    );
    let (start, quick) = (&c.panels["start"], &c.panels["quick"]);
    assert_eq!((start.width, start.tabs.len(), start.align), (700, 1, "start"));
    assert_eq!((quick.width, quick.tabs.len(), quick.edge, quick.align, quick.part), (300, 1, "top", "center", ""));
    assert!(!c.panels["volume"].volume && c.panels["mine"].volume);
}

#[test]
fn a_file_that_nobody_changed_gets_what_is_new() {
    let old = "general {\n    gaps_in = 1\n}\n# more\n";
    let sum = old.bytes().fold(0xcbf29ce484222325u64, |sum, byte| (sum ^ byte as u64).wrapping_mul(0x100000001b3));
    for more in ["", "\n# The look from moonveil:\nsource = look.conf\n", "\n# The look from void-dots:\r\nsource = C:\\a b\\look.conf\r\n"] {
        assert_eq!(renewed(&format!("{old}{more}"), &[sum]), Some(format!("{DEFAULT}{more}")));
    }
    for text in [DEFAULT.to_string(), format!("{old}bar {{\n    size = 30\n}}\n"), format!("# mine\n{old}"), format!("{old}# mine\n"), String::new()] {
        assert_eq!(renewed(&text, &[sum]), None, "{text:?}");
    }
    assert_eq!(renewed(DEFAULT, OLD_DEFAULTS), None);
}

/// Every setting, action and key must be known and in the documentation, and
/// every example there has to work as it is written.
#[test]
fn documentation() {
    let text = std::fs::read_to_string("docs/configuration.md").unwrap();
    let need = |what: &str| assert!(text.contains(&format!("`{what}`")), "{what} is not in docs/configuration.md");
    let mut reader = Reader::new(Config::new(), Path::new(""));
    for name in SETTINGS {
        let (section, name) = name.split_once(':').unwrap();
        assert!(reader.set(section, name, "").is_some(), "{section}: {name} is on the list, but isn't read");
        need(name);
    }
    for name in ITEM_SETTINGS {
        assert!(Item::new("x").set(name, "").is_some(), "{name} is on the list, but isn't read");
        need(name);
    }
    for name in PANEL_SETTINGS {
        assert!(PanelConf::new("x").set(name, "").is_some(), "{name} is on the list, but isn't read");
        need(name);
    }
    all_options().for_each(|o| need(o.name));
    ACTIONS.iter().chain(ITEM_KINDS).chain(&COLOUR_NAMES).for_each(|name| need(name));
    KEYS.iter().for_each(|(name, _)| need(name));
    EVENTS.iter().for_each(|(name, ..)| need(name));
    MESSAGE_KINDS.iter().for_each(|name| need(name));
    GLYPHS.iter().for_each(|(name, _)| need(name));
    FACTS.iter().for_each(|name| need(&format!("{{{name}}}")));
    parse("").items.keys().filter(|name| !name.starts_with("own_")).for_each(|name| need(name));
    let parts: Vec<&str> = text.split("```ini\n").skip(1).collect();
    assert!(parts.len() > 9);
    for part in parts {
        let example = part.split("```").next().unwrap();
        assert_eq!(problems(&parse(&format!("$mod = CTRL ALT\n{example}"))), Vec::<String>::new(), "{example}");
    }
}

#[test]
fn examples() {
    for (name, _) in EXAMPLES.iter().filter(|(name, _)| *name != SHORTCUTS) {
        let c = parse(&format!("source = {name}"));
        assert_eq!(problems(&c), Vec::<String>::new(), "{name}");
        assert!(c.panels.len() > 4 && c.frame > 0, "{name}");
    }
    let c = parse("");
    assert_eq!((c.frame, c.panels.len()), (0, 6), "nobody asked for more");
}

#[test]
fn items() {
    let c = parse("item a {\n text = {cpu}% of {time:%H}\n click = panel, p\n}\nitem clock {\n font_size = 20\n}\npanel p {\n row = a, clock\n tab = Two, wifi\n row = ram\n}\nbar {\n center = a\n}");
    assert_eq!(problems(&c), Vec::<String>::new());
    assert_eq!((c.panels["p"].tabs.len(), &c.items["clock"].text[..], c.items["clock"].font_size), (2, "{clock}", 20));
    for wrong in [
        "bar {\n left = nothing\n}",
        "bar {\n left = a\n}\nitem a {\n type = apps\n}",
        "item a {\n text = {nothing}\n}",
        "item a {\n icon = nothing\n}",
        "item a {\n click = dance\n}",
        "item a {\n click = panel, nowhere\n}",
        "item a {\n hover = nowhere\n}",
        "bind = ALT, A, panel, nowhere",
        "panel p {\n row = nothing\n}",
        "panel p {\n edge = up\n}",
        "source = nowhere.conf",
        "command = Lock, lock",
        "item a {\n type = group\n items = nothing\n}",
        "item a {\n type = group\n items = b\n}\nitem b {\n type = group\n items = clock, a\n}",
    ] {
        assert_eq!(problems(&parse(wrong)).len(), 1, "{wrong}");
    }
}

/// A copy of an item is another one, but the same one in newer settings isn't.
#[test]
fn like_another_one() {
    let c = parse("item a {\n type = calendar\n}\nitem b {\n like = a\n}\npanel p {\n row = a, b\n}");
    c.items["a"].month.set(3);
    assert_eq!((c.items["b"].kind, c.items["b"].month.get()), ("calendar", 0));
}
