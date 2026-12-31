package main

import (
	"fmt"
	"math"
	"os"
	"path/filepath"
	"strings"
)

// A set of colours that fit together, made from one colour or from the
// wallpaper. They can be used in the settings as $accent, $surface and so on.

// shade is a colour as people see it: how light, how strong, and which hue.
type shade struct{ light, strong, hue float64 }

func toLinear(v uint32) float64 {
	f := float64(v&0xff) / 255
	if f <= 0.04045 {
		return f / 12.92
	}
	return math.Pow((f+0.055)/1.055, 2.4)
}

// shadeOf uses the Oklab colour space. The colour is 0xrrggbb.
func shadeOf(rgb uint32) shade {
	r, g, b := toLinear(rgb>>16), toLinear(rgb>>8), toLinear(rgb)
	l := math.Cbrt(0.4122214708*r + 0.5363325363*g + 0.0514459929*b)
	m := math.Cbrt(0.2119034982*r + 0.6806995451*g + 0.1073969566*b)
	s := math.Cbrt(0.0883024619*r + 0.2817188376*g + 0.6299787005*b)
	x := 1.9779984951*l - 2.4285922050*m + 0.4505937099*s
	y := 0.0259040371*l + 0.7827717662*m - 0.8086757660*s
	return shade{0.2104542553*l + 0.7936177850*m - 0.0040720468*s, math.Hypot(x, y), math.Atan2(y, x)}
}

func (o shade) rgb() uint32 {
	for strong := o.strong; ; strong *= 0.9 { // until the screen can show it
		x, y := strong*math.Cos(o.hue), strong*math.Sin(o.hue)
		l := math.Pow(o.light+0.3963377774*x+0.2158037573*y, 3)
		m := math.Pow(o.light-0.1055613458*x-0.0638541728*y, 3)
		s := math.Pow(o.light-0.0894841775*x-1.2914855480*y, 3)
		all := [3]float64{4.0767416621*l - 3.3077115913*m + 0.2309699292*s, -1.2684380046*l + 2.6097574011*m - 0.3413193965*s, -0.0041960863*l - 0.7034186147*m + 1.7076147010*s}
		fits, out := true, uint32(0)
		for _, v := range all {
			fits = fits && v > -0.001 && v < 1.001
			v = min(max(v, 0), 1)
			if v <= 0.0031308 {
				v *= 12.92
			} else {
				v = 1.055*math.Pow(v, 1/2.4) - 0.055
			}
			out = out<<8 | uint32(v*255+0.5)
		}
		if fits || strong < 0.001 {
			return out
		}
	}
}

// colourNames is in the order of the documentation.
var colourNames = []string{"$background", "$surface", "$raised", "$text", "$muted", "$accent", "$onaccent", "$soft", "$secondary", "$tertiary", "$error", "$outline", "$deep"}

func palette(from shade, light bool) map[string]string {
	soft := min(from.strong, 0.12) / 0.12 // a grey wallpaper gets a grey set
	set := []shade{{0.18, 0.014, 0}, {0.23, 0.018, 0}, {0.29, 0.024, 0}, {0.93, 0.010, 0}, {0.70, 0.022, 0}, {0.80, 0.110, 0}, {0.22, 0.040, 0}, {0.38, 0.060, 0}, {0.82, 0.030, 0}, {0.82, 0.075, 1.15}, {0.78, 0.110, 99}, {0.42, 0.018, 0}, {0.38, 0.090, 0}}
	if light {
		set = []shade{{0.975, 0.009, 0}, {0.94, 0.018, 0}, {0.90, 0.026, 0}, {0.24, 0.025, 0}, {0.48, 0.030, 0}, {0.47, 0.110, 0}, {0.98, 0.008, 0}, {0.86, 0.055, 0}, {0.47, 0.042, 0}, {0.55, 0.070, 1.15}, {0.45, 0.170, 99}, {0.78, 0.020, 0}, {0.86, 0.055, 0}}
	}
	all := map[string]string{}
	for i, name := range colourNames {
		one := set[i]
		if one.hue > 90 { // red stays red
			one.hue = 0.45
		} else {
			one.strong, one.hue = one.strong*soft, from.hue+one.hue
		}
		all[name] = fmt.Sprintf("rgb(%06x)", one.rgb())
	}
	return all
}

// writeColours fills in the files that other programs read their colours from.
// {accent} becomes d3a4f4 there, and {mode} light or dark.
func (c *config) writeColours() {
	for _, one := range c.writes {
		raw, err := readShared(one[0])
		if err != nil {
			c.problems = append(c.problems, "colors: write can't read "+one[0])
			continue
		}
		text := strings.ReplaceAll(string(raw), "{mode}", map[bool]string{true: "light", false: "dark"}[c.light])
		for name, value := range c.shades {
			text = strings.ReplaceAll(text, "{"+name[1:]+"}", value[4:10])
		}
		to := one[1]
		if pretend.on { // nothing of the user is changed by a test
			to = os.Getenv("VOIDTILE_STATE") + "." + filepath.Base(to)
		}
		if old, err := readShared(to); err == nil && string(old) == text {
			continue
		}
		os.MkdirAll(filepath.Dir(to), 0o755)
		if err := os.WriteFile(to, []byte(text), 0o644); err != nil {
			c.problems = append(c.problems, "colors: write can't change "+to)
		}
	}
}

// smallWallpaper gives the wallpaper, small. The shell has one ready, but that
// can be so blurred that a small spot of colour is gone.
func smallWallpaper() *image {
	var source uintptr
	if startPlus() {
		call(pPlusFile, wide(wallpaper()), ptr(&source))
	}
	if f := develop(source, 256); f != nil && len(f.frames) > 0 {
		return f.frames[0]
	}
	return shellImage(wallpaper(), 96)
}

// mainShade finds the colour that stands out in a picture, and whether the
// picture is light.
func mainShade(i *image) (shade, bool) {
	main, bright := standsOut(i, false)
	if main.strong < 0.1 {
		main, bright = standsOut(i, true)
	}
	return main, bright
}

// standsOut does that. With paper, the picture is a drawing on something pale:
// what differs from that counts, however small it is, such as a red seal.
func standsOut(i *image, paper bool) (shade, bool) {
	var weight, x, y [24]float64
	light, count, enough := 0.0, float64(max(1, len(i.bits))), 0.0006
	under := struct{ x, y float64 }{}
	if paper {
		enough = 0.00000000005
		for _, one := range i.bits {
			o := shadeOf(one & 0xffffff)
			under.x += o.strong * math.Cos(o.hue) / count
			under.y += o.strong * math.Sin(o.hue) / count
		}
	}
	for _, one := range i.bits {
		o := shadeOf(one & 0xffffff)
		light += o.light
		a, b := o.strong*math.Cos(o.hue)-under.x, o.strong*math.Sin(o.hue)-under.y
		strong, hue := math.Hypot(a, b), math.Atan2(b, a)
		if strong < 0.03 || o.light < 0.15 || o.light > 0.97 {
			continue
		}
		much := strong
		if paper {
			much = strong * strong * strong * strong
		}
		at := int((hue/(2*math.Pi)+1)*24) % 24
		weight[at] += much
		x[at] += much * math.Cos(o.hue)
		y[at] += much * math.Sin(o.hue)
	}
	best := 0
	near := func(list [24]float64, at int) float64 { return list[(at+23)%24] + list[at] + list[(at+1)%24] }
	for at := range weight {
		if near(weight, at) > near(weight, best) {
			best = at
		}
	}
	bright := light/count > 0.62
	if near(weight, best) < count*enough {
		return shade{0.6, 0.01, 1}, bright
	}
	return shade{0.6, 0.12, math.Atan2(near(y, best), near(x, best))}, bright
}
