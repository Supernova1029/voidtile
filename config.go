package main

import (
	_ "embed"
	"fmt"
	"hash/fnv"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"syscall"
	"time"
)

//go:embed standard.conf
var standardText string

//go:embed shortcuts.conf
var shortcutText string

//go:embed default.conf
var defaultText string

//go:embed examples/drawers.conf
var drawers string

var examples = map[string]string{"builtin:drawers": drawers, "builtin:shortcuts": shortcutText}

type config struct {
	gapsIn, gapsOut      int32
	leastWide, leastHigh int32
	border               bool
	active, passive      uint32
	rounding             bool
	layout               string // dwindle or follow
	icons                bool   // on the desktop
	followMouse          bool
	terminal             string // powershell, cmd or a command

	share  float64
	delay  int
	column int

	bar      string // own, windows or none
	position string
	size     int32
	left     []string
	right    []string
	centre   []string
	clock    string
	font     string
	fontSize int32
	barRound int32
	back     uint32
	text     uint32
	barOn    uint32
	barOff   uint32

	signFont string
	signs    map[string]string // the sign of each program
	margin   int32
	between  bool // the middle of the bar is that of the free part
	zoom     int32
	grey     bool
	curve    [4]float64
	panelMs  int
	shadow   int32
	fontList []string

	motion                             bool // windows glide to their places
	moves                              map[string]movement
	curves                             map[string][4]float64
	belong                             []belongs
	corner                             int32 // how round windows are, 0 is as Windows does it
	dimSpecial, gapsSpecial, gapsAlone int32
	duration                           int

	frame, frameRound int32 // around the screen
	colFrame          int64
	pictures          string // the folder with wallpapers

	colours, mode string // where $accent and the others come from
	accent        uint32
	shades        map[string]string // $accent and the others, as they are now
	writes        [][2]string       // files to fill in with them
	light         bool              // how the colours turned out

	favorites, hiddenApps []string
	messages              []string
	messageTime           int
	scroll                []string // what the wheel does on the bar

	items    map[string]*item
	panels   map[string]*panelConf
	commands []order
	needed   []need
	where    string // the line being read
	from     string // and the name of its file, if it is not the first one
	folder   string
	files    []string // that were read, besides the first one

	replace []string // the parts of Windows that ours are used for
	part    string   // the one being read
	own     []bind   // the shortcuts of those
	usual   bool     // the usual shortcuts are being read

	binds    []bind
	grabs    []bind // with the mouse; the key is a button
	rules    []rule
	start    []string
	problems []string
}

type bind struct {
	mods, key    uint32
	action, more string
	where        string // it was written
	part         string // it is one of ours, for this part of Windows
}

// rule says how to treat the windows of a program, or with some title.
type rule struct{ action, exe, title string }

func whole[T any](low, high int, set func(*T, int)) func(*T, string) error {
	return func(c *T, value string) error {
		n, err := strconv.Atoi(value)
		if err != nil || n < low || n > high {
			return fmt.Errorf("must be a whole number from %d to %d", low, high)
		}
		set(c, n)
		return nil
	}
}

func yesNo[T any](set func(*T, bool)) func(*T, string) error {
	return func(c *T, value string) error {
		switch strings.ToLower(value) {
		case "true", "yes", "on", "1":
			set(c, true)
		case "false", "no", "off", "0":
			set(c, false)
		default:
			return fmt.Errorf("must be true or false")
		}
		return nil
	}
}

func oneOf[T any](set func(*T, string), choices ...string) func(*T, string) error {
	return func(c *T, value string) error {
		for _, choice := range choices {
			if value == choice {
				set(c, value)
				return nil
			}
		}
		return fmt.Errorf("must be one of: %s", strings.Join(choices, ", "))
	}
}

var colourText = regexp.MustCompile(`^(?:rgb\(|#|0x)([0-9a-fA-F]{6})\)?$`)

// colour turns rgb(rrggbb) into a number, in the order that Windows wants.
func colour[T any](set func(*T, uint32)) func(*T, string) error {
	return func(c *T, value string) error {
		match := colourText.FindStringSubmatch(value)
		if match == nil {
			return fmt.Errorf("must be a colour like rgb(4c9aff)")
		}
		n, _ := strconv.ParseUint(match[1], 16, 32)
		set(c, uint32(n>>16&0xff|n&0xff00|n&0xff<<16))
		return nil
	}
}

// items are the names of what to show, which may be written down later on.
func items(set func(*config, []string)) func(*config, string) error {
	return func(c *config, value string) error {
		list := pieces(value)
		set(c, list)
		c.need(list)
		return nil
	}
}

func (c *config) need(names []string) {
	for _, name := range names {
		c.needed = append(c.needed, need{c.where, name})
	}
}

// listOf takes some of the choices, or none.
func listOf(set func(*config, []string), choices ...string) func(*config, string) error {
	return func(c *config, value string) error {
		list := pieces(value)
		if value == "none" {
			list = nil
		}
		for _, one := range list {
			if !contains(choices, one) {
				return fmt.Errorf("doesn't know %q, only %s", one, strings.Join(choices, ", "))
			}
		}
		set(c, list)
		return nil
	}
}

// need is a name that has to exist in the end.
type need struct{ where, name string }

type order struct {
	name, more, icon string
	act              bind
}

func words[T any](set func(*T, string)) func(*T, string) error {
	return func(c *T, value string) error {
		if value == "" {
			return fmt.Errorf("can't be empty")
		}
		set(c, value)
		return nil
	}
}

// settings lists everything that can stand in a section.
var settings = map[string]func(*config, string) error{
	"general:layout":              oneOf(func(c *config, s string) { c.layout = s }, "dwindle", "follow"),
	"general:replace":             (*config).setReplace,
	"general:desktop_icons":       yesNo(func(c *config, b bool) { c.icons = b }),
	"general:gaps_in":             whole(0, 200, func(c *config, n int) { c.gapsIn = int32(n) }),
	"general:gaps_single":         whole(0, 200, func(c *config, n int) { c.gapsAlone = int32(n) }),
	"general:gaps_special":        whole(0, 300, func(c *config, n int) { c.gapsSpecial = int32(n) }),
	"general:dim_special":         whole(0, 90, func(c *config, n int) { c.dimSpecial = int32(n) }),
	"animations:bezier":           (*config).addCurve,
	"animations:animation":        (*config).addMovement,
	"general:gaps_out":            whole(0, 200, func(c *config, n int) { c.gapsOut = int32(n) }),
	"general:min_width":           whole(100, 2000, func(c *config, n int) { c.leastWide = int32(n) }),
	"general:min_height":          whole(60, 2000, func(c *config, n int) { c.leastHigh = int32(n) }),
	"general:border":              yesNo(func(c *config, b bool) { c.border = b }),
	"general:col.active_border":   colour(func(c *config, n uint32) { c.active = n }),
	"general:col.inactive_border": colour(func(c *config, n uint32) { c.passive = n }),
	"general:rounding":            (*config).setRounding,
	"colors:write": func(c *config, s string) error {
		from, to, two := strings.Cut(s, ",")
		if !two {
			return fmt.Errorf("needs two files: what to read, and what to write")
		}
		one := [2]string{filled(strings.TrimSpace(from)), filled(strings.TrimSpace(to))}
		for i, name := range one {
			if !filepath.IsAbs(name) {
				one[i] = filepath.Join(c.folder, name)
			}
		}
		c.writes = append(c.writes, one)
		return nil
	},
	"general:terminal":          words(func(c *config, s string) { c.terminal = s }),
	"general:follow_mouse":      yesNo(func(c *config, b bool) { c.followMouse = b }),
	"animations:enabled":        yesNo(func(c *config, b bool) { c.motion = b }),
	"animations:duration":       whole(0, 2000, func(c *config, n int) { c.duration = n }),
	"animations:panel_duration": whole(0, 3000, func(c *config, n int) { c.panelMs = n }),
	"animations:curve": func(c *config, s string) error {
		curve, err := readCurve(s)
		if err == nil {
			c.curve = curve
		}
		return err
	},
	"general:text_smoothing": oneOf(func(c *config, s string) { c.grey = s == "gray" }, "color", "gray"),
	"general:scale":          whole(50, 300, func(c *config, n int) { c.zoom = int32(n) }),
	"bar:margin":             whole(0, 60, func(c *config, n int) { c.margin = int32(n) }),
	"bar:center_in":          oneOf(func(c *config, s string) { c.between = s == "free" }, "bar", "free"),
	"bar:icon_font":          words(func(c *config, s string) { c.signFont = s }),
	"frame:shadow":           whole(0, 40, func(c *config, n int) { c.shadow = int32(n) }),
	"follow:size":            whole(30, 90, func(c *config, n int) { c.share = float64(n) / 100 }),
	"follow:delay":           whole(0, 5000, func(c *config, n int) { c.delay = n }),
	"follow:column":          whole(1, 20, func(c *config, n int) { c.column = n }),
	"bar:mode":               oneOf(func(c *config, s string) { c.bar = s }, "own", "windows", "none"),
	"bar:position":           oneOf(func(c *config, s string) { c.position = s }, "bottom", "top", "left", "right"),
	"bar:size":               whole(20, 200, func(c *config, n int) { c.size = int32(n) }),
	"bar:left":               items(func(c *config, l []string) { c.left = l }),
	"bar:center":             items(func(c *config, l []string) { c.centre = l }),
	"frame:size":             whole(0, 100, func(c *config, n int) { c.frame = int32(n) }),
	"frame:rounding":         whole(0, 200, func(c *config, n int) { c.frameRound = int32(n) }),
	"frame:col.background":   colour(func(c *config, n uint32) { c.colFrame = int64(n) }),
	"colors:source":          oneOf(func(c *config, s string) { c.colours = s }, "accent", "wallpaper"),
	"colors:mode":            oneOf(func(c *config, s string) { c.mode = s }, "dark", "light", "auto"),
	"colors:accent":          colour(func(c *config, n uint32) { c.accent = n }),
	"wallpapers:folder":      words(func(c *config, s string) { c.pictures = s }),
	"bar:right":              items(func(c *config, l []string) { c.right = l }),
	"bar:scroll":             listOf(func(c *config, l []string) { c.scroll = l }, "workspaces", "volume", "brightness"),
	"messages:show":          listOf(func(c *config, l []string) { c.messages = l }, messageKinds...),
	"messages:duration":      whole(500, 60000, func(c *config, n int) { c.messageTime = n }),
	"bar:clock":              words(func(c *config, s string) { c.clock = s }),
	"bar:font":               words(func(c *config, s string) { c.font = s }),
	"bar:font_size":          whole(6, 40, func(c *config, n int) { c.fontSize = int32(n) }),
	"bar:rounding":           whole(0, 60, func(c *config, n int) { c.barRound = int32(n) }),
	"bar:col.background":     colour(func(c *config, n uint32) { c.back = n }),
	"bar:col.text":           colour(func(c *config, n uint32) { c.text = n }),
	"bar:col.active":         colour(func(c *config, n uint32) { c.barOn = n }),
	"bar:col.inactive":       colour(func(c *config, n uint32) { c.barOff = n }),
}

// actions lists what a shortcut can do, and what may come after it.
var actions = map[string]*regexp.Regexp{
	"movefocus":              regexp.MustCompile(`^[lrud]$`),
	"movewindow":             regexp.MustCompile(`^[lrud]$`),
	"resize":                 regexp.MustCompile(`^[+-]?\d{1,2}$`),
	"resizeactive":           regexp.MustCompile(`^[+-]?\d{1,4} [+-]?\d{1,4}$`),
	"togglesplit":            regexp.MustCompile(`^$`),
	"fullscreen":             regexp.MustCompile(`^[01]?$`),
	"togglespecialworkspace": regexp.MustCompile(`^\S*$`),
	"pin":                    regexp.MustCompile(`^$`),
	"pip":                    regexp.MustCompile(`^$`),
	"centerwindow":           regexp.MustCompile(`^$`),
	"app":                    regexp.MustCompile(`.`),
	"terminal":               regexp.MustCompile(`^$`),
	"killactive":             regexp.MustCompile(`^$`),
	"workspace":              regexp.MustCompile(`^([1-9]|[+-]1)$`),
	"movetoworkspace":        regexp.MustCompile(`^([1-9]|[+-]1|special(:\S+)?)$`),
	"movetoworkspacesilent":  regexp.MustCompile(`^([1-9]|[+-]1|special(:\S+)?)$`),
	"togglefloating":         regexp.MustCompile(`^$`),
	"pause":                  regexp.MustCompile(`^$`),
	"settings":               regexp.MustCompile(`^$`),
	"reload":                 regexp.MustCompile(`^$`),
	"exec":                   regexp.MustCompile(`.`),
	"panic":                  regexp.MustCompile(`^$`),
	"panel":                  regexp.MustCompile(`^\S+$`),
	"volume":                 regexp.MustCompile(`^([+-]?\d{1,3}|mute)$`),
	"media":                  regexp.MustCompile(`^(play|next|previous|stop|show|close)$`),
	"power":                  regexp.MustCompile(`^(lock|sleep|logout|restart|shutdown)$`),
	"wallpaper":              regexp.MustCompile(`.`),
	"brightness":             regexp.MustCompile(`^[+-]?\d{1,3}$`),
	"toggle":                 regexp.MustCompile(`^(wifi|bluetooth|microphone|game_mode|do_not_disturb)$`),
	"colors":                 regexp.MustCompile(`^(light|dark|auto|toggle)$`),
	"notifications":          regexp.MustCompile(`^clear$`),
	"startmenu":              regexp.MustCompile(`^(windows)?$`),
	"switch":                 regexp.MustCompile(`^(next|previous|all)$`),
}

var modifiers = map[string]uint32{"ALT": 1, "CTRL": 2, "CONTROL": 2, "SHIFT": 4, "SUPER": 8, "WIN": 8}

var keys = map[string]uint32{
	"left": 0x25, "up": 0x26, "right": 0x27, "down": 0x28,
	"return": 0x0D, "enter": 0x0D, "space": 0x20, "tab": 0x09, "escape": 0x1B, "backspace": 0x08,
	"delete": 0x2E, "insert": 0x2D, "home": 0x24, "end": 0x23, "pageup": 0x21, "pagedown": 0x22,
	"minus": 0xBD, "equal": 0xBB, "comma": 0xBC, "period": 0xBE, "slash": 0xBF, "semicolon": 0xBA,
	"volumeup": 0xAF, "volumedown": 0xAE, "volumemute": 0xAD, "print": 0x2C, "pause": 0x13,
	"grave": 0xC0, "bracketleft": 0xDB, "bracketright": 0xDD, "backslash": 0xDC, "apostrophe": 0xDE,
}

func parseKey(text string) (uint32, bool) {
	name := strings.ToLower(text)
	if name == "" {
		return 0, false
	}
	if code, known := keys[name]; known {
		return code, true
	}
	if len(name) == 1 && (name[0] >= 'a' && name[0] <= 'z' || name[0] >= '0' && name[0] <= '9') {
		return uint32(strings.ToUpper(name)[0]), true
	}
	if n, err := strconv.Atoi(strings.TrimPrefix(name, "f")); err == nil && name[0] == 'f' && n >= 1 && n <= 24 {
		return uint32(0x70 + n - 1), true
	}
	return 0, false
}

var comment = regexp.MustCompile(`(^|\s)#( .*|#.*)?$|^\s*#.*$`)

// parse reads settings on top of the built-in ones. A wrong line is reported
// and skipped, so that one typing mistake doesn't take everything down.
func parse(text string) *config { return parseIn(text, "") }

func parseIn(text, folder string) *config {
	read := func(vars map[string]string) *config {
		c := &config{folder: folder, items: map[string]*item{}, panels: map[string]*panelConf{}, signs: map[string]string{}, moves: map[string]movement{}, curves: map[string][4]float64{}, dimSpecial: 20, gapsSpecial: 40, gapsAlone: -1, margin: 4, zoom: 100, colFrame: -1, colours: "accent", mode: "dark", accent: 0xff9a4c, replace: partNames, messages: messageKinds, messageTime: 4000, pictures: `%USERPROFILE%\Pictures\Wallpapers`}
		vars["$here"] = folder
		c.read(ownItems, vars, 0)
		c.read(standardText, vars, 0)
		c.binds, c.grabs, c.rules, c.start, c.belong = nil, nil, nil, nil, nil
		c.part = partNames[0]
		c.read(shellText, vars, 0)
		c.part = ""
		c.read(text, vars, 0)
		c.joinParts()
		return c
	}
	c := read(palette(shade{0.6, 0.12, 4.4}, false))
	if !strings.Contains(text, "colors") && !strings.Contains(text, "builtin:drawers") && len(c.files) == 0 {
		c.shades = palette(shade{0.6, 0.12, 4.4}, false)
		return c.checked()
	}
	// The colours have to be known before the rest is read.
	from := shadeOf(swapped(c.accent))
	mode := c.mode
	if remembered.Mode != "" {
		mode = remembered.Mode
	}
	light := mode == "light"
	if c.colours == "wallpaper" {
		begin()
		if picture := smallWallpaper(); picture != nil {
			bright := false
			from, bright = mainShade(picture)
			light = light || mode == "auto" && bright
		}
	}
	set := palette(from, light)
	c = read(set).checked()
	c.light, c.shades = light, palette(from, light)
	return c
}

// loops reports whether a group contains itself, maybe by way of another one.
func (c *config) loops(it *item, start string, deep int) bool {
	if it == nil || it.kind != "group" && it.kind != "column" || deep > len(c.items) {
		return deep > len(c.items)
	}
	for _, name := range it.inside {
		if name == start || c.loops(c.items[name], start, deep+1) {
			return true
		}
	}
	return false
}

// checked reports names that nothing belongs to.
func (c *config) checked() *config {
	for name, it := range c.items {
		if c.loops(it, name, 0) {
			it.inside = nil
			c.problems = append(c.problems, fmt.Sprintf("item %s: this group contains itself", name))
		}
	}
	for _, name := range append(append(append([]string{}, c.left...), c.centre...), c.right...) {
		if it := c.items[name]; it != nil && panelOnly[it.kind] {
			c.problems = append(c.problems, fmt.Sprintf("item %s: %s only works in a panel, not on the bar", name, it.kind))
		}
	}
	for _, one := range c.needed {
		if c.items[one.name] == nil {
			c.problems = append(c.problems, fmt.Sprintf("%s: doesn't know %q", one.where, one.name))
		}
	}
	for _, it := range c.items {
		for _, b := range []bind{it.click, it.rightClick, it.up, it.down} {
			if b.action == "panel" && c.panels[b.more] == nil {
				c.problems = append(c.problems, fmt.Sprintf("item %s: there is no panel %q", it.name, b.more))
			}
		}
		if it.hover != "" && c.panels[it.hover] == nil {
			c.problems = append(c.problems, fmt.Sprintf("item %s: there is no panel %q", it.name, it.hover))
		}
	}
	for _, b := range c.binds {
		if b.action == "panel" && c.panels[b.more] == nil {
			c.problems = append(c.problems, fmt.Sprintf("%s: there is no panel %q", b.where, b.more))
		}
	}
	sort.Strings(c.problems)
	return c
}

var envPlace = regexp.MustCompile(`%([A-Za-z_][A-Za-z0-9_()]*)%`)

// filled puts the folders of the user in place of names such as %APPDATA%.
func filled(text string) string {
	return envPlace.ReplaceAllStringFunc(text, func(name string) string {
		if value, known := os.LookupEnv(name[1 : len(name)-1]); known {
			return value
		}
		return name
	})
}

// include reads another file as if it stood here.
func (c *config) include(name string, vars map[string]string, deep int) error {
	if deep > 5 {
		return fmt.Errorf("goes round in circles")
	}
	if text, known := examples[name]; known {
		before := c.usual
		c.usual = before || name == "builtin:shortcuts"
		c.read(text, vars, deep+1)
		c.usual = before
		return nil
	}
	path := filled(name)
	if !filepath.IsAbs(path) {
		path = filepath.Join(c.folder, path)
	}
	c.files = append(c.files, path) // also if it is not there yet
	raw, err := readShared(path)
	if err != nil {
		return fmt.Errorf("can't read %s", path)
	}
	// What that file names is looked for next to it.
	folder, from := c.folder, c.from
	c.folder, c.from = filepath.Dir(path), filepath.Base(path)+" "
	vars["$here"] = c.folder
	c.read(strings.TrimPrefix(string(raw), "\ufeff"), vars, deep+1)
	c.folder, c.from = folder, from
	vars["$here"] = folder
	return nil
}

// wrongFile is the file with the first mistake, if it is not the first one.
func (c *config) wrongFile() string {
	for _, one := range c.files {
		if len(c.problems) > 0 && strings.HasPrefix(c.problems[0], filepath.Base(one)+" ") {
			return one
		}
	}
	return ""
}

// addFont lets this program use a font that isn't installed.
func (c *config) addFont(name string) error {
	path := filled(name)
	if !filepath.IsAbs(path) {
		path = filepath.Join(c.folder, path)
	}
	if _, err := os.Stat(path); err != nil {
		return fmt.Errorf("can't read %s", path)
	}
	if !contains(c.fontList, path) {
		c.fontList = append(c.fontList, path)
	}
	return nil
}

// panelTime is how long panels take to open.
func (c *config) panelTime() time.Duration {
	if c.panelMs > 0 {
		return time.Duration(c.panelMs) * time.Millisecond
	}
	return time.Duration(c.duration) * time.Millisecond * 5 / 4
}

// along tells how far a movement of panels is after some time. It can go a bit
// too far and come back, if the curve says so.
func (c *config) along(since time.Duration) float64 {
	if !c.motion || c.panelTime() <= 0 || since >= c.panelTime() {
		return 1
	}
	return bend(c.curve, float64(since)/float64(c.panelTime()))
}

// addCurve reads a line such as: bezier = quick, 0.05, 0.7, 0.1, 1
func (c *config) addCurve(value string) error {
	name, rest, _ := strings.Cut(value, ",")
	curve, err := readCurve(rest)
	if err != nil {
		return fmt.Errorf("must be a name and four numbers, such as quick, 0.05, 0.7, 0.1, 1")
	}
	c.curves[strings.TrimSpace(name)] = curve
	return nil
}

func readCurve(text string) (curve [4]float64, err error) {
	part := pieces(text)
	if len(part) != 4 {
		return curve, fmt.Errorf("must be four numbers, such as 0.38, 1.21, 0.22, 1")
	}
	for i, one := range part {
		n, err := strconv.ParseFloat(one, 64)
		if err != nil || n < -3 || n > 3 || i%2 == 0 && (n < 0 || n > 1) {
			return curve, fmt.Errorf("must be four numbers, such as 0.38, 1.21, 0.22, 1")
		}
		curve[i] = n
	}
	return curve, nil
}

var movements = []string{"windows", "windowsIn", "windowsMove", "workspaces", "specialWorkspace", "border"}

// addMovement reads a line such as: animation = workspaces, 1, 5, quick, slide
// The number is in tenths of a second, as in Hyprland.
func (c *config) addMovement(value string) error {
	part := pieces(value)
	if len(part) < 2 || len(part) > 5 {
		return fmt.Errorf("must look like: workspaces, 1, 5, default, slide")
	}
	for len(part) < 5 {
		part = append(part, "")
	}
	if !contains(movements, part[0]) {
		return fmt.Errorf("doesn't know %q, only %s", part[0], strings.Join(movements, ", "))
	}
	how := movement{}
	if part[1] == "1" {
		n, err := strconv.ParseFloat(part[2], 64)
		if err != nil || n < 0 || n > 50 {
			return fmt.Errorf("needs how long it takes after the 1, in tenths of a second")
		}
		how.ms = int(n * 100)
	} else if part[1] != "0" {
		return fmt.Errorf("needs 1 for on or 0 for off after the name")
	}
	if part[3] != "" && part[3] != "default" {
		curve, known := c.curves[part[3]]
		if !known {
			return fmt.Errorf("doesn't know the curve %q, it needs a bezier line above", part[3])
		}
		how.curve = curve
	}
	style, size, _ := strings.Cut(part[4], " ")
	if size = strings.TrimSpace(size); size != "" {
		n, err := strconv.Atoi(strings.TrimSuffix(size, "%"))
		if err != nil || n < 1 || n > 100 {
			return fmt.Errorf("can't use %q, it must be a part such as 80%%", size)
		}
		how.part = float64(n) / 100
	}
	window := strings.HasPrefix(part[0], "windows")
	switch {
	case style == "" && window:
		how.part = 0.87
	case style == "" && part[0] == "specialWorkspace":
		how.vertical, how.fade, how.part = true, true, 0.15
	case style == "" || window && style == "popin" || !window && style == "slide":
	case !window && style == "slidevert":
		how.vertical = true
	case !window && style == "fade":
		how.fade = true
	case !window && (style == "slidefade" || style == "slidefadevert"):
		how.fade, how.vertical = true, style == "slidefadevert"
		if how.part == 0 {
			how.part = 0.15
		}
	default:
		return fmt.Errorf("can't use the style %q for %s", style, part[0])
	}
	if part[0] == "windows" {
		c.moves["windowsIn"], c.moves["windowsMove"] = how, how
		return nil
	}
	c.moves[part[0]] = how
	return nil
}

// addSpecial reads a line such as: special = chat, exe:discord.exe, Discord
func (c *config) addSpecial(value string) error {
	part := strings.SplitN(value, ",", 3)
	if len(part) < 2 {
		return fmt.Errorf("must look like: chat, exe:discord.exe, Discord")
	}
	one := belongs{name: strings.TrimSpace(part[0])}
	kind, text, _ := strings.Cut(strings.TrimSpace(part[1]), ":")
	text = strings.ToLower(strings.TrimSpace(text))
	switch {
	case one.name == "" || strings.Contains(one.name, " ") || text == "":
		return fmt.Errorf("must look like: chat, exe:discord.exe, Discord")
	case kind == "exe":
		one.which.exe = text
	case kind == "title":
		one.which.title = text
	default:
		return fmt.Errorf("needs exe:name.exe or title:some words after the name")
	}
	if len(part) == 3 {
		one.start = strings.TrimSpace(part[2])
	}
	c.belong = append(c.belong, one)
	return nil
}

func parseAction(value string) (bind, error) {
	action, more, _ := strings.Cut(value, ",")
	b := bind{action: strings.TrimSpace(action), more: strings.TrimSpace(more)}
	allowed, known := actions[b.action]
	if !known {
		return b, fmt.Errorf("doesn't know the action %q", b.action)
	}
	if !allowed.MatchString(b.more) {
		return b, fmt.Errorf("can't use %q after %s", b.more, b.action)
	}
	return b, nil
}

func (c *config) addCommand(value string) error {
	part := strings.SplitN(value, ",", 4)
	if len(part) < 4 {
		return fmt.Errorf("must look like: Name, icon, what it does, action")
	}
	one := order{name: strings.TrimSpace(part[0]), icon: strings.TrimSpace(part[1]), more: strings.TrimSpace(part[2])}
	if _, err := glyph(one.icon); err != nil {
		return err
	}
	var err error
	if one.act, err = parseAction(part[3]); err == nil {
		c.commands = append(c.commands, one)
	}
	return err
}

func (c *config) read(text string, vars map[string]string, deep int) {
	section := ""
	for i, line := range strings.Split(text, "\n") {
		wrong := func(format string, more ...any) {
			c.problems = append(c.problems, fmt.Sprintf("%sline %d: ", c.from, i+1)+fmt.Sprintf(format, more...))
		}
		line = strings.TrimSpace(comment.ReplaceAllString(strings.TrimRight(line, "\r"), ""))
		switch {
		case line == "":
			continue
		case line == "}":
			if section == "" {
				wrong("this } closes nothing")
			}
			section = ""
			continue
		case strings.HasSuffix(line, "{"):
			if section != "" {
				wrong("%s is still open, a } is missing above", section)
			}
			section = strings.TrimSpace(strings.TrimSuffix(line, "{"))
			kind, name, _ := strings.Cut(section, " ")
			name = strings.TrimSpace(name)
			if kind == "item" && c.items[name] == nil {
				c.items[name] = newItem(name)
			} else if kind == "panel" {
				c.openPanel(name)
			}
			continue
		}
		c.where = fmt.Sprintf("%sline %d", c.from, i+1)
		name, value, ok := strings.Cut(line, "=")
		name, value = strings.TrimSpace(name), strings.TrimSpace(value)
		if !ok {
			wrong("expected something like: name = value")
			continue
		}
		if strings.HasPrefix(name, "$") {
			vars[name] = value
			continue
		}
		// Longer names first, so that $mod doesn't spoil $mod2.
		for size := 40; size > 1; size-- {
			for from, to := range vars {
				if len(from) == size {
					value = strings.ReplaceAll(value, from, to)
				}
			}
		}
		if section != "" {
			known, err := false, error(nil)
			if kind, which, _ := strings.Cut(section, " "); kind == "item" && which != "" {
				if name == "like" { // it begins as another one
					known = true
					if from := c.items[value]; from == nil {
						err = fmt.Errorf("doesn't know %q, it has to stand above", value)
					} else {
						which = strings.TrimSpace(which)
						one := *from
						one.name = which
						c.items[which] = &one
					}
				} else if set := itemSettings[name]; set != nil {
					it := c.items[strings.TrimSpace(which)]
					known, err = true, set(it, value)
					if name == "items" {
						c.need(it.inside)
					}
				}
			} else if kind == "panel" && which != "" {
				if set := panelSettings[name]; set != nil {
					known, err = true, c.setPanel(strings.TrimSpace(which), name, value, set)
					if name == "row" {
						c.need(pieces(value))
					}
				}
			} else if set := settings[section+":"+name]; set != nil {
				known, err = true, set(c, value)
			}
			if !known {
				wrong("%s has no setting called %q", section, name)
			} else if err != nil {
				wrong("%s %v", name, err)
			}
			continue
		}
		var err error
		switch name {
		case "bind":
			err = c.addBind(value)
		case "part":
			if c.part == "" { // only in shell.conf
				err = fmt.Errorf("doesn't belong outside of a section")
			} else {
				c.part = value
			}
		case "bindm":
			err = c.addGrab(value)
		case "unbind":
			err = c.unbind(value)
		case "special":
			err = c.addSpecial(value)
		case "windowrule":
			err = c.addRule(value)
		case "source":
			err = c.include(value, vars, deep)
		case "command":
			err = c.addCommand(value)
		case "font_file":
			err = c.addFont(value)
		case "app_icon":
			exe, icon, _ := strings.Cut(value, ",")
			exe, icon = strings.ToLower(strings.TrimSuffix(strings.TrimSpace(exe), ".exe")), strings.TrimSpace(icon)
			if _, err = glyph(icon); err == nil {
				c.signs[exe] = icon
			}
		case "favorite":
			c.favorites = append(c.favorites, pieces(value)...)
		case "hidden_app":
			c.hiddenApps = append(c.hiddenApps, pieces(value)...)
		case "exec-once":
			c.start = append(c.start, value)
		default:
			err = fmt.Errorf("doesn't belong outside of a section")
		}
		if err != nil {
			wrong("%s %v", name, err)
		}
	}
	if section != "" {
		c.problems = append(c.problems, c.from+section+" is never closed with a }")
	}
}

func parseModifiers(text string) (uint32, error) {
	mods := uint32(0)
	for _, name := range strings.FieldsFunc(text, func(r rune) bool { return r == ' ' || r == '+' || r == '_' }) {
		code, known := modifiers[strings.ToUpper(name)]
		if !known {
			return 0, fmt.Errorf("doesn't know the modifier %q", name)
		}
		mods |= code
	}
	return mods, nil
}

var mouseButtons = map[string]uint32{"mouse:272": buttonLeft, "mouse:273": buttonRight, "mouse:274": buttonMiddle}

func (c *config) addGrab(value string) error {
	part := strings.Split(value, ",")
	if len(part) != 3 {
		return fmt.Errorf("must look like: SUPER, mouse:272, movewindow")
	}
	mods, err := parseModifiers(part[0])
	if err != nil {
		return err
	}
	if mods == 0 {
		return fmt.Errorf("needs a key such as SUPER, or you couldn't click any more")
	}
	button, known := mouseButtons[strings.TrimSpace(part[1])]
	if !known {
		button, known = parseKey(strings.TrimSpace(part[1])) // or a key, held down
	}
	if !known {
		return fmt.Errorf("only knows mouse:272 (left), mouse:273 (right), mouse:274 (middle) and keys")
	}
	action := strings.TrimSpace(part[2])
	if action != "movewindow" && action != "resizewindow" {
		return fmt.Errorf("can only do movewindow and resizewindow")
	}
	c.grabs = append(c.grabs, bind{mods: mods, key: button, action: action, where: c.where})
	return nil
}

func (c *config) addBind(value string) error {
	part := strings.SplitN(value, ",", 4)
	for len(part) < 4 {
		part = append(part, "")
	}
	for i := range part {
		part[i] = strings.TrimSpace(part[i])
	}
	mods, err := parseModifiers(part[0])
	if err != nil {
		return err
	}
	b := bind{mods: mods, action: part[2], more: part[3], where: c.where}
	if b.mods, b.key, err = whichKey(mods, part[1]); err != nil {
		return err
	}
	allowed, known := actions[b.action]
	if !known {
		return fmt.Errorf("doesn't know the action %q", b.action)
	}
	if !allowed.MatchString(b.more) {
		return fmt.Errorf("can't use %q after %s", b.more, b.action)
	}
	if c.part != "" {
		b.part = c.part
		c.own = append(c.own, b)
		return nil
	}
	if c.usual { // what the user said goes first
		for _, one := range c.binds {
			if one.mods == b.mods && one.key == b.key {
				return nil
			}
		}
	}
	c.forget(b.mods, b.key) // the last one counts
	c.binds = append(c.binds, b)
	return nil
}

// whichKey also knows the wheel, and the Windows key alone.
func whichKey(mods uint32, name string) (uint32, uint32, error) {
	switch strings.ToLower(name) {
	case "mouse_up", "mouse_down":
		if mods == 0 {
			return 0, 0, fmt.Errorf("needs a key such as SUPER, or you couldn't scroll any more")
		}
		if strings.ToLower(name) == "mouse_up" {
			return mods, wheelUp, nil
		}
		return mods, wheelDown, nil
	case "super", "super_l":
		if mods&^8 != 0 {
			return 0, 0, fmt.Errorf("can only use the Windows key alone")
		}
		return 0, 0x5B, nil
	}
	code, known := parseKey(name)
	if !known {
		return 0, 0, fmt.Errorf("doesn't know the key %q", name)
	}
	return mods, code, nil
}

func (c *config) forget(mods, key uint32) {
	kept := c.binds[:0]
	for _, one := range c.binds {
		if one.mods != mods || one.key != key {
			kept = append(kept, one)
		}
	}
	c.binds = kept
	own := c.own[:0]
	for _, one := range c.own {
		if one.mods != mods || one.key != key {
			own = append(own, one)
		}
	}
	c.own = own
}

// unbind takes a shortcut away that stands further up.
func (c *config) unbind(value string) error {
	first, second, _ := strings.Cut(value, ",")
	mods, err := parseModifiers(first)
	if err != nil {
		return err
	}
	mods, key, err := whichKey(mods, strings.TrimSpace(second))
	if err == nil {
		c.forget(mods, key)
	}
	return err
}

func (c *config) addRule(value string) error {
	action, which, _ := strings.Cut(value, ",")
	kind, text, ok := strings.Cut(strings.TrimSpace(which), ":")
	r := rule{action: strings.TrimSpace(action)}
	text = strings.ToLower(strings.TrimSpace(text))
	if r.action != "ignore" && r.action != "float" {
		return fmt.Errorf("must start with ignore or float")
	}
	switch {
	case ok && text != "" && kind == "exe":
		r.exe = text
	case ok && text != "" && kind == "title":
		r.title = text
	default:
		return fmt.Errorf("must end with exe:name.exe or title:some words")
	}
	c.rules = append(c.rules, r)
	return nil
}

// treat gives what the rules say about a window: ignore, float or nothing.
func (c *config) treat(exe, title string) string {
	for _, r := range c.rules {
		if r.exe != "" && r.exe == strings.ToLower(exe) || r.title != "" && strings.Contains(strings.ToLower(title), r.title) {
			return r.action
		}
	}
	return ""
}

// change replaces one value in the text of a config file, and leaves the
// rest, comments included, as it is. If it is there more often, the last one
// is the one that counts.
func change(text, section, name, value string) string {
	lines := strings.Split(text, "\n")
	inside, found, end := "", -1, -1
	for i, line := range lines {
		bare := strings.TrimSpace(comment.ReplaceAllString(strings.TrimRight(line, "\r"), ""))
		if strings.HasSuffix(bare, "{") {
			inside = strings.TrimSpace(strings.TrimSuffix(bare, "{"))
		} else if bare == "}" {
			if inside == section {
				end = i
			}
			inside = ""
		} else if key, _, ok := strings.Cut(bare, "="); ok && inside == section && strings.TrimSpace(key) == name {
			found = i
		}
	}
	if found < 0 && end < 0 {
		return adding(text, section, name, value)
	}
	if found < 0 { // the setting wasn't there yet
		lines[end] = "    " + name + " = " + value + "\n" + lines[end]
		return strings.Join(lines, "\n")
	}
	line := lines[found]
	_, old, _ := strings.Cut(strings.TrimSpace(comment.ReplaceAllString(strings.TrimRight(line, "\r"), "")), "=")
	old = strings.TrimSpace(old)
	at := strings.Index(line, "=") + 1
	rest := line[at:]
	if old != "" {
		rest = rest[strings.Index(rest, old)+len(old):]
		if spaces := len(rest) - len(strings.TrimLeft(rest, " ")); spaces > 1 { // keep comments in line
			rest = strings.Repeat(" ", max(1, spaces+len(old)-len(value))) + strings.TrimLeft(rest, " ")
		}
	}
	lines[found] = line[:at] + " " + value + rest
	return strings.Join(lines, "\n")
}

// adding puts a value at the end of the text.
func adding(text, section, name, value string) string {
	return strings.TrimRight(text, "\r\n") + "\n\n" + section + " {\n    " + name + " = " + value + "\n}\n"
}

// changeFor does that so that it has an effect: a file that is read later on,
// with source, may have the last word.
func changeFor(text, folder string, o option, value string) string {
	next := change(text, o.section, o.name, value)
	if o.now(parseIn(strings.TrimPrefix(next, "\ufeff"), folder)) != value {
		next = adding(text, o.section, o.name, value)
	}
	return next
}

func configFile() string {
	folder, err := os.UserConfigDir()
	if err != nil {
		folder = "."
	}
	return filepath.Join(folder, "voidtile", "voidtile.conf")
}

// oldDefaults are the default.conf files of earlier versions.
var oldDefaults = map[uint64]bool{0x5ccb18002ab8ea3d: true, 0xa4cfe80ad03608b2: true, 0xeb7ac199ec26313c: true, 0x2e9922f1c9692d4f: true, 0xd3c12e69c17ebe64: true, 0xad0bbb8f13d6cb48: true, 0x5978e37b5b170a99: true, 0x95d2638634a17455: true, 0x52617806a0236e41: true}

// Not from crypto: those packages reserve 32 MB for themselves.
func fingerprint(raw []byte) uint64 {
	sum := fnv.New64a()
	sum.Write(raw)
	return sum.Sum64()
}

// byInstaller is what the installer of a look, such as moonveil, puts at the end.
var byInstaller = regexp.MustCompile(`^\s*(# The look from [\w-]+:\r?\nsource = [^\n]*\s*)?$`)

// renewed gives a file that nobody changed what is new. What an installer put
// at the end stays.
func renewed(raw []byte) ([]byte, bool) {
	if strings.HasPrefix(string(raw), defaultText) {
		return raw, false
	}
	sum, end := fnv.New64a(), 0
	for i := range raw {
		if sum.Write(raw[i : i+1]); oldDefaults[sum.Sum64()] {
			end = i + 1
		}
	}
	if end == 0 || !byInstaller.Match(raw[end:]) {
		return raw, false
	}
	return append([]byte(defaultText), raw[end:]...), true
}

// readShared reads a file that an editor may replace at the same time. With
// os.ReadFile, the editor would get an error then.
func readShared(path string) ([]byte, error) {
	name, err := syscall.UTF16PtrFromString(path)
	if err != nil {
		return nil, err
	}
	const all = syscall.FILE_SHARE_READ | syscall.FILE_SHARE_WRITE | 4 // and to delete or rename
	handle, err := syscall.CreateFile(name, syscall.GENERIC_READ, all, nil, syscall.OPEN_EXISTING, 0, 0)
	if err != nil {
		return nil, &os.PathError{Op: "open", Path: path, Err: err}
	}
	file := os.NewFile(uintptr(handle), path)
	defer file.Close()
	return io.ReadAll(file)
}

// loadConfig reads the file, and writes the first one if there is none. That
// is only for the start: later, a missing file is one that is being saved.
func loadConfig(path string) *config {
	raw, err := readShared(path)
	if os.IsNotExist(err) {
		os.MkdirAll(filepath.Dir(path), 0o755)
		raw, err = []byte(defaultText), os.WriteFile(path, []byte(defaultText), 0o644)
	}
	return configFrom(path, raw, err)
}

func configFrom(path string, raw []byte, err error) *config {
	if next, old := renewed(raw); err == nil && old {
		raw, err = next, os.WriteFile(path, next, 0o644)
	}
	recall(path)
	c := parseIn(strings.TrimPrefix(string(raw), "\ufeff"), filepath.Dir(path))
	if gameMode {
		c.calm()
	}
	if err != nil {
		c.problems = append(c.problems, err.Error())
	}
	return c
}
