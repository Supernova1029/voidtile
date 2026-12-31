package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
)

// remembered is what the user chose with a click instead of in the settings.
// It is in a small file next to voidtile.conf.
var remembered struct {
	Mode      string   `json:",omitempty"` // light or dark, instead of the one in the settings
	Favorites []string `json:",omitempty"` // that the user added
	Others    []string `json:",omitempty"` // and took off
	path      string
}

func recall(config string) {
	remembered.Mode, remembered.Favorites, remembered.Others = "", nil, nil
	remembered.path = filepath.Join(filepath.Dir(config), "choices.json")
	if raw, err := os.ReadFile(remembered.path); err == nil {
		json.Unmarshal(raw, &remembered)
	}
	if remembered.Mode != "light" && remembered.Mode != "" {
		remembered.Mode = "dark"
	}
}

func remember() {
	raw, _ := json.MarshalIndent(remembered, "", "  ")
	// A new file first, so that a crash can't leave half of one.
	if os.WriteFile(remembered.path+".new", raw, 0o644) == nil {
		os.Rename(remembered.path+".new", remembered.path)
	}
}

func holds(list []string, name string) bool {
	for _, one := range list {
		if strings.EqualFold(one, name) {
			return true
		}
	}
	return false
}

func without(list []string, name string) []string {
	var rest []string
	for _, one := range list {
		if !strings.EqualFold(one, name) {
			rest = append(rest, one)
		}
	}
	return rest
}

// favorite tells whether a program comes first in the search.
func (c *config) favorite(name string) bool {
	return holds(remembered.Favorites, name) || holds(c.favorites, name) && !holds(remembered.Others, name)
}

func (c *config) turnFavorite(name string) {
	if c.favorite(name) {
		remembered.Favorites = without(remembered.Favorites, name)
		if holds(c.favorites, name) {
			remembered.Others = append(remembered.Others, name)
		}
	} else {
		remembered.Others = without(remembered.Others, name)
		if !holds(c.favorites, name) {
			remembered.Favorites = append(remembered.Favorites, name)
		}
	}
	remember()
}

// gameMode is on until the user turns it off, or voidtile ends.
var gameMode bool

// calm takes away what costs a game time: movement, shadows and gaps.
func (c *config) calm() {
	c.motion, c.gapsIn, c.gapsOut, c.shadow, c.rounding = false, 0, 0, 0, false
}
