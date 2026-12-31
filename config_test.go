package main

import (
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func TestDefaults(t *testing.T) {
	c := parse(defaultText)
	if len(c.problems) > 0 {
		t.Fatal(c.problems)
	}
	if c.gapsIn != 8 || c.share != 0.68 || c.active != 0xff9a4c || c.clock != "%H:%M" || len(c.left) != 2 || len(c.binds) != 63 || c.leastWide != 300 || !c.motion || len(c.grabs) != 2 || c.layout != "dwindle" || c.icons {
		t.Errorf("%+v", c)
	}
	if b := c.binds[4]; b.mods != 1|2|4 || b.key != 0x25 || b.action != "movewindow" || b.more != "l" {
		t.Errorf("%+v", b)
	}
	if empty := parse(""); empty.gapsIn != 8 || len(empty.binds) != 11 {
		t.Error("an empty file should keep the built-in settings, without shortcuts")
	}
}

// What the user says goes before the usual shortcuts, wherever it stands.
func TestShortcuts(t *testing.T) {
	usual := "source = builtin:shortcuts\n"
	mine := "bind = SUPER, Q, reload\n"
	for _, text := range []string{usual + mine, mine + usual, usual + "unbind = SUPER, Q\n" + mine} {
		c, found := parse(text), 0
		for _, b := range c.binds {
			if b.mods == 8 && b.key == 'Q' {
				if found++; b.action != "reload" {
					t.Errorf("%q: %+v", text, b)
				}
			}
		}
		if found != 1 || len(c.problems) > 0 {
			t.Error(text, found, c.problems)
		}
	}
	keys := map[uint32]bool{}
	for _, b := range parse("$mod = SUPER ALT\n" + usual).binds {
		if b.action == "settings" {
			keys[b.mods] = true
		}
	}
	if !keys[8|1] || len(keys) != 1 {
		t.Error("$mod of the user doesn't count:", keys)
	}
	if lines := strings.Count(defaultText, "\n"); lines > 50 {
		t.Error("the file for the user should stay short:", lines)
	}
}

func TestMistakes(t *testing.T) {
	for text, want := range map[string]string{
		"general {\n gaps_in = many\n}":          "line 2: gaps_in must be a whole number",
		"general {\n gap = 3\n}":                 `line 2: general has no setting called "gap"`,
		"general {\n border = maybe\n}":          "true or false",
		"bar {\n position = middle\n}":           "must be one of: bottom",
		"bar {\n left = clock, weather\n}":       `doesn't know "weather"`,
		"general {\n gaps_in = 3":                "never closed",
		"}":                                      "closes nothing",
		"hello":                                  "name = value",
		"bind = CTRL, nokey, killactive":         "the key",
		"bind = CTRL, , killactive":              "the key",
		"bind = HYPER, Q, killactive":            "the modifier",
		"bind = CTRL, Q, explode":                "the action",
		"bind = CTRL, Q, movefocus, x":           `can't use "x"`,
		"bind = CTRL":                            "the key",
		"windowrule = hug, exe:a.exe":            "ignore or float",
		"windowrule = float, a.exe":              "must end with",
		"general {\n col.active_border = red\n}": "must be a colour",
	} {
		c := parse(text)
		if len(c.problems) != 1 || !strings.Contains(c.problems[0], want) {
			t.Errorf("%q gave %q, wanted %q", text, c.problems, want)
		}
	}
}

func TestDetails(t *testing.T) {
	c := parse("$a = CTRL\n$ab = ALT\nbind = $ab, F12, exec, cmd /c echo a, b # note\r\nwindowrule = ignore, exe:Discord.exe\ngeneral {\n col.active_border = #112233 # blue\n}\n#bind = broken")
	if len(c.problems) > 0 {
		t.Fatal(c.problems)
	}
	if b := c.binds[0]; b.mods != 1 || b.key != 0x7B || b.more != "cmd /c echo a, b" {
		t.Errorf("%+v", b)
	}
	if c.active != 0x332211 {
		t.Errorf("%x", c.active)
	}
	if c.treat("DISCORD.exe", "x") != "ignore" || c.treat("other.exe", "x") != "" {
		t.Error("rules")
	}
}

func TestChange(t *testing.T) {
	text := change(standardText, "general", "gaps_in", "24")
	text = change(text, "bar", "size", "50")
	text = change(text, "bar", "position", "top")
	c := parse(text)
	if len(c.problems) > 0 || c.gapsIn != 24 || c.size != 50 || c.position != "top" || c.share != 0.68 {
		t.Error(c.problems, c.gapsIn, c.size, c.position)
	}
	if !strings.Contains(text, "gaps_in = 24                         # between windows\n") {
		t.Error("the comment moved or vanished")
	}
	if strings.Count(text, "\n") != strings.Count(standardText, "\n") {
		t.Error("lines were added")
	}
	for _, start := range []string{"", "general {\n    border = true\n}\n"} {
		if c := parse(change(start, "general", "gaps_in", "3")); c.gapsIn != 3 || len(c.problems) > 0 {
			t.Errorf("after %q: %+v", start, c.problems)
		}
	}
}

// The settings window has the last word, also if another file is read after
// what it changes.
func TestChangeFor(t *testing.T) {
	folder := t.TempDir()
	os.WriteFile(filepath.Join(folder, "look.conf"), []byte("general {\n    gaps_in = 7\n}\n"), 0o644)
	var o option
	for _, one := range options {
		if one.name == "gaps_in" {
			o = one
		}
	}
	text := defaultText + "\nsource = look.conf\n"
	for _, value := range []string{"11", "12", "13"} {
		text = changeFor(text, folder, o, value)
		if now := parseIn(text, folder); o.now(now) != value || len(now.problems) > 0 {
			t.Error(value, o.now(now), now.problems)
		}
	}
	if strings.Count(text, "gaps_in =") != 2 {
		t.Error("it piles up:", strings.Count(text, "gaps_in ="))
	}
}

func TestChoice(t *testing.T) {
	old := pretend
	defer func() { pretend = old; clear(factCache) }()
	c, it := parse(""), newItem("x")
	for _, bare := range []bool{false, true} {
		pretend.on, pretend.bare = true, bare
		clear(factCache)
		want := "pause"
		if bare {
			want = "play"
		}
		if now := c.expand(it, "{playing:pause,play}"); now != want {
			t.Error(bare, now)
		}
	}
}

func TestWatch(t *testing.T) {
	old, program := pretend, app
	defer func() { pretend, app = old, program }()
	pretend.on, app = false, newProgramForTest()
	var w watch[int]
	var count atomic.Int32
	look := func() int { return int(count.Add(1)) }
	if w.get(time.Hour, look, equal) != 0 {
		t.Error("it waited")
	}
	until := func(n int) bool {
		for i := 0; i < 100; i++ {
			if w.get(time.Hour, look, equal) == n {
				return true
			}
			time.Sleep(10 * time.Millisecond)
		}
		return false
	}
	if !until(1) {
		t.Error("it never looked")
	}
	if w.again(); !until(2) {
		t.Error("it didn't look again")
	}
}

func newProgramForTest() *program { return &program{} }

func TestFavorites(t *testing.T) {
	recall(filepath.Join(t.TempDir(), "voidtile.conf"))
	defer recall(filepath.Join(t.TempDir(), "none", "voidtile.conf"))
	c := parse("favorite = Firefox, Mail\nhidden_app = Junk")
	c.turnFavorite("Firefox")
	c.turnFavorite("Paint")
	if c.favorite("firefox") || !c.favorite("Mail") || !c.favorite("Paint") {
		t.Error(remembered)
	}
	recall(strings.Replace(remembered.path, "choices.json", "voidtile.conf", 1)) // as after a new start
	if c.favorite("firefox") || !c.favorite("Paint") {
		t.Error("not remembered", remembered)
	}
	c.turnFavorite("Firefox")
	c.turnFavorite("Paint")
	if !c.favorite("Firefox") || c.favorite("Paint") || len(c.problems) > 0 {
		t.Error(remembered, c.problems)
	}
}

// An editor may take the file away while it is being read.
func TestShared(t *testing.T) {
	folder := t.TempDir()
	one, two := filepath.Join(folder, "one"), filepath.Join(folder, "two")
	os.WriteFile(one, []byte(strings.Repeat("# words\n", 5000)), 0o644)
	stop, read, names := make(chan bool), make(chan int), []string{one, two}
	go func() {
		n := 0
		for {
			select {
			case <-stop:
				read <- n
				return
			default:
				for _, name := range names {
					if raw, err := readShared(name); err == nil && len(raw) > 0 {
						n++
					}
				}
			}
		}
	}()
	failed := 0
	for i := 0; i < 400; i++ {
		if os.Rename(one, two) != nil {
			failed++
			continue
		}
		one, two = two, one
	}
	stop <- true
	if n := <-read; failed > 0 || n == 0 {
		t.Errorf("%d of 400 failed, read %d times", failed, n)
	}
}

func TestForget(t *testing.T) {
	defer func() { messages = nil }()
	one := said{kind: "colors", title: "One", until: time.Now().Add(time.Hour)}
	messages = []said{one}
	var p panel
	if p.forget(one); !unsay() || len(messages) != 0 {
		t.Error("it comes back", messages)
	}
}

func TestPart(t *testing.T) {
	var all []*trayIcon
	for i := 0; i < 10; i++ {
		all = append(all, &trayIcon{id: uint32(i)})
	}
	var some tray
	seen := map[uint32]bool{}
	for i := 0; i < 4; i++ {
		list, others := some.part(all, 4)
		if len(list)+others != 10 || len(list) > 3 {
			t.Error(len(list), others)
		}
		for _, one := range list {
			seen[one.id] = true
		}
		some.from += len(list)
	}
	if len(seen) != 10 {
		t.Error("some never show", seen)
	}
	if list, others := some.part(all, 10); len(list) != 10 || others != 0 {
		t.Error(len(list), others)
	}
	if list, others := some.part(all, 0); len(list) != 0 || others != 10 {
		t.Error(len(list), others)
	}
}

func TestBars(t *testing.T) {
	for _, one := range []struct{ strength, bars int32 }{{0, 0}, {24, 0}, {25, 1}, {74, 2}, {75, 3}, {100, 3}} {
		if n := (network{strength: one.strength}).bars(); n != one.bars {
			t.Error(one, n)
		}
	}
}

func TestNotches(t *testing.T) {
	up, down := 0, 0
	for _, turned := range []int16{60, 60, 30, -120, -40, -40, -40, 240} {
		notches(uintptr(uint16(turned))<<16, func(is bool) {
			if is {
				up++
			} else {
				down++
			}
		})
	}
	if up != 3 || down != 2 {
		t.Error(up, down)
	}
}

func TestFilled(t *testing.T) {
	t.Setenv("VOIDTILE_TEST_NAME", `C:\Some Folder`)
	for from, to := range map[string]string{`%VOIDTILE_TEST_NAME%\a`: `C:\Some Folder\a`, `100% of %NOTHING_LIKE_THAT% 5%`: `100% of %NOTHING_LIKE_THAT% 5%`, `C:\$x`: `C:\$x`} {
		if now := filled(from); now != to {
			t.Error(from, now)
		}
	}
	if folder := filled(parse("").pictures); strings.Contains(folder, "%") {
		t.Error("the folder with wallpapers:", folder)
	}
}

// Every setting, action and key must be in the documentation.
func TestDocumentation(t *testing.T) {
	raw, err := os.ReadFile("docs/configuration.md")
	if err != nil {
		t.Skip(err)
	}
	text := string(raw)
	need := func(what string) {
		if !strings.Contains(text, "`"+what+"`") {
			t.Errorf("%s is not in docs/configuration.md", what)
		}
	}
	for name := range settings {
		_, name, _ = strings.Cut(name, ":")
		need(name)
	}
	for _, name := range optionNames() {
		need(name)
	}
	for name := range actions {
		need(name)
	}
	for name := range keys {
		need(name)
	}
	for name := range parse("").items {
		if !strings.HasPrefix(name, "own_") {
			need(name)
		}
	}
	for name := range itemSettings {
		need(name)
	}
	for name := range panelSettings {
		need(name)
	}
	for name := range facts {
		need("{" + name + "}")
	}
	for name := range glyphs {
		need(name)
	}
	for _, name := range append(append([]string{}, itemKinds...), colourNames...) {
		need(name)
	}
}

func TestClock(t *testing.T) {
	now := time.Date(2026, 12, 31, 9, 5, 7, 0, time.UTC)
	for pattern, want := range map[string]string{"%H:%M": "09:05", "%a %d %b, %I.%M %p": "Thu 31 Dec, 09.05 AM", "100%%": "100%", "%": "%"} {
		if got := clockText(pattern, now); got != want {
			t.Errorf("%s gave %s, wanted %s", pattern, got, want)
		}
	}
}

// A settings file that nobody changed gets what is new, and others don't.
func TestOldDefaults(t *testing.T) {
	path := filepath.Join(t.TempDir(), "voidtile.conf")
	old := []byte("# an earlier version\n")
	oldDefaults[fingerprint(old)] = true
	defer delete(oldDefaults, fingerprint(old))
	for text, want := range map[string]string{string(old): defaultText, string(old) + "# mine\n": string(old) + "# mine\n"} {
		os.WriteFile(path, []byte(text), 0o644)
		loadConfig(path)
		if raw, _ := os.ReadFile(path); string(raw) != want {
			t.Errorf("%q became %q", text, raw)
		}
	}
	if oldDefaults[fingerprint([]byte(defaultText))] {
		t.Error("the newest one isn't old")
	}
}

func TestMouse(t *testing.T) {
	c := parse("bindm = CTRL ALT, mouse:274, resizewindow")
	if len(c.problems) > 0 || len(c.grabs) != 1 || c.grabs[0].mods != 3 || c.grabs[0].key != buttonMiddle {
		t.Errorf("%+v", c)
	}
	for _, wrong := range []string{", mouse:272, movewindow", "SUPER, mouse:1, movewindow", "SUPER, mouse:272, dance", "SUPER, mouse:272"} {
		if c := parse("bindm = " + wrong); len(c.problems) != 1 || len(c.grabs) != 0 {
			t.Errorf("%q gave %v", wrong, c.problems)
		}
	}
	for _, at := range []point{{0, 0}, {1599, 899}, {-300, 20}, {5000, -7}} {
		if unpack(pack(at)) != at {
			t.Error(at, "changed on the way")
		}
	}
}

// Ours are there until the user has something else for it.
func TestOwnParts(t *testing.T) {
	has := func(c *config, mods, key uint32) string {
		for _, b := range c.binds {
			if b.mods == mods && b.key == key {
				return b.action + " " + b.more
			}
		}
		return ""
	}
	c := parse("")
	if has(c, 1, 9) != "switch next" || has(c, 0, 0x5B) != "panel start" || !c.panels["volume"].volume || !c.panels["notes"].message || !c.takesPopups() {
		t.Errorf("not all there: %v", c.binds)
	}
	c = parse("general {\n replace = switcher\n}")
	if len(c.binds) != 3 || c.panels["volume"].volume || c.panels["notes"].message || c.takesPopups() || c.replaced() != "switcher" {
		t.Errorf("only one was asked for: %v", c.binds)
	}
	if c = parse("general {\n replace = none\n}"); len(c.binds) != 0 || len(c.problems) != 0 {
		t.Errorf("none was asked for: %v %v", c.binds, c.problems)
	}
	c = parse("bind = SUPER, A, killactive\nunbind = ALT, tab\nbind = SUPER, super, startmenu")
	if has(c, 8, 'A') != "killactive " || has(c, 1, 9) != "" || has(c, 5, 9) == "" || has(c, 0, 0x5B) != "startmenu " || len(c.binds) != 10 {
		t.Errorf("the user goes first: %v", c.binds)
	}
	c = parse("panel start {\n width = 700\n}\npanel quick {\n width = 300\n row = clock\n edge = top\n}\npanel mine {\n open_on_volume = true\n row = clock\n}")
	if p := c.panels["start"]; p.width != 700 || len(p.tabs) != 1 || p.align != "start" {
		t.Errorf("one thing should be different: %+v", p)
	}
	if p := c.panels["quick"]; p.width != 300 || len(p.tabs) != 1 || p.edge != "top" || p.align != "center" || p.part != "" {
		t.Errorf("nothing of ours should be left: %+v", p)
	}
	if c.panels["volume"].volume || !c.panels["mine"].volume {
		t.Error("two for the volume")
	}
	if c = parse("part = start"); len(c.problems) != 1 {
		t.Error("that is not for users")
	}
}

func TestExamples(t *testing.T) {
	for name := range examples {
		if name == "builtin:shortcuts" {
			continue
		}
		c := parse("source = " + name)
		if len(c.problems) > 0 || len(c.panels) < 5 || c.frame == 0 {
			t.Errorf("%s: %d panels, %v", name, len(c.panels), c.problems)
		}
	}
	if c := parse(""); c.frame != 0 || len(c.panels) != 6 || c.back != 0x221a16 {
		t.Errorf("nobody asked for that: %+v", c)
	}
}

// Every example in the documentation has to work as it is written there.
func TestDocumentedExamples(t *testing.T) {
	raw, err := os.ReadFile("docs/configuration.md")
	if err != nil {
		t.Fatal(err)
	}
	parts := strings.Split(string(raw), "```ini\n")
	if len(parts) < 10 {
		t.Fatalf("only %d examples", len(parts)-1)
	}
	for _, part := range parts[1:] {
		text, _, _ := strings.Cut(part, "```")
		if c := parse("$mod = CTRL ALT\n" + text); len(c.problems) > 0 {
			t.Errorf("%s\n%q", text, c.problems)
		}
	}
}

func TestItems(t *testing.T) {
	c := parse("item a {\n text = {cpu}% of {time:%H}\n click = panel, p\n}\nitem clock {\n font_size = 20\n}\npanel p {\n row = a, clock\n tab = Two, wifi\n row = ram\n}\nbar {\n center = a\n}")
	if len(c.problems) > 0 || len(c.panels["p"].tabs) != 2 || c.items["clock"].text != "{clock}" || c.items["clock"].fontSize != 20 {
		t.Errorf("%+v", c.problems)
	}
	for _, wrong := range []string{
		"bar {\n left = nothing\n}", "bar {\n left = a\n}\nitem a {\n type = apps\n}", "item a {\n text = {nothing}\n}", "item a {\n icon = nothing\n}", "item a {\n click = dance\n}",
		"item a {\n click = panel, nowhere\n}", "item a {\n hover = nowhere\n}", "bind = ALT, A, panel, nowhere", "panel p {\n row = nothing\n}",
		"panel p {\n edge = up\n}", "source = nowhere.conf", "command = Lock, lock", "item a {\n type = group\n items = nothing\n}", "item a {\n type = group\n items = b\n}\nitem b {\n type = group\n items = clock, a\n}",
	} {
		if c := parse(wrong); len(c.problems) != 1 {
			t.Errorf("%q gave %q", wrong, c.problems)
		}
	}
}

// Files can be split up, and a mistake says in which one it is.
func TestInclude(t *testing.T) {
	folder := t.TempDir()
	os.WriteFile(filepath.Join(folder, "more.conf"), []byte("$gap = 33\ngeneral {\n gaps_in = $gap\n border = maybe\n}"), 0o644)
	os.WriteFile(filepath.Join(folder, "loop.conf"), []byte("source = loop.conf"), 0o644)
	c := parseIn("source = more.conf", folder)
	if c.gapsIn != 33 || len(c.problems) != 1 || !strings.HasPrefix(c.problems[0], "more.conf line 4") || len(c.files) != 1 {
		t.Errorf("%d %q %q", c.gapsIn, c.problems, c.files)
	}
	if c := parseIn("source = loop.conf", folder); len(c.problems) != 1 {
		t.Errorf("%q", c.problems)
	}
}

func TestPalette(t *testing.T) {
	for _, rgb := range []uint32{0x4c9aff, 0xc01020, 0x20a040, 0x808080, 0, 0xffffff} {
		if back := shadeOf(rgb).rgb(); max(back>>16&255, rgb>>16&255)-min(back>>16&255, rgb>>16&255) > 1 || max(back&255, rgb&255)-min(back&255, rgb&255) > 1 {
			t.Errorf("%06x became %06x", rgb, back)
		}
		for _, light := range []bool{false, true} {
			all := palette(shadeOf(rgb), light)
			value := func(name string) float64 {
				n, _ := strconv.ParseUint(all[name][4:10], 16, 32)
				return shadeOf(uint32(n)).light
			}
			for _, pair := range [][2]string{{"$text", "$background"}, {"$text", "$raised"}, {"$accent", "$background"}, {"$onaccent", "$accent"}} {
				if gap := value(pair[0]) - value(pair[1]); gap*gap < 0.16 {
					t.Errorf("%06x: %v can't be read (%.2f)", rgb, pair, gap)
				}
			}
		}
	}
	red := &image{4, 1, []uint32{0xff202020, 0xffc02030, 0xff202020, 0xff202020}}
	if one, light := mainShade(red); light || one.hue < -0.2 || one.hue > 0.8 {
		t.Errorf("%+v %v", one, light)
	}
}

func TestMatch(t *testing.T) {
	order := []string{"Code", "Codec Pack", "Visual Studio Code", "Unicode", "Cool Old Demo Editor", "Paint"}
	last := 99
	for _, name := range order {
		now := match(name, "code")
		if now >= last {
			t.Errorf("%s has %d, the one before %d", name, now, last)
		}
		last = now
	}
	if last != 0 {
		t.Error("Paint isn't code")
	}
}

func TestRenewed(t *testing.T) {
	old, start := "general {\n    gaps_in = 1\n}\n# more\n", "general {\n    gaps_in = 1\n}\n"
	for _, one := range []string{old, start} {
		oldDefaults[fingerprint([]byte(one))] = true
		defer delete(oldDefaults, fingerprint([]byte(one)))
	}
	more := "\n# The look from void-dots:\nsource = look.conf\n"
	for _, one := range []string{old, start} {
		if now, yes := renewed([]byte(one + more)); !yes || string(now) != defaultText+more {
			t.Error("not renewed:", one)
		}
	}
	for _, one := range []string{defaultText, defaultText + more, old + "bar {\n    size = 30\n}\n", "# mine\n" + old, old + "# mine\n", old + more + "# mine\n", "", more} {
		if now, yes := renewed([]byte(one)); yes || string(now) != one {
			t.Errorf("should have stayed: %.60q", one)
		}
	}
}
