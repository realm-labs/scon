package scon

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
	"unicode/utf8"
)

func FuzzParseString(f *testing.F) {
	addConformanceSeeds(f)
	f.Fuzz(func(t *testing.T, source string) {
		if !utf8.ValidString(source) {
			t.Skip()
		}
		_, _ = ParseString(source)
	})
}

func addConformanceSeeds(f *testing.F) {
	f.Add("")
	f.Add("# comment\n")
	f.Add("name = \"demo\"\n")
	root := filepath.Clean("../../tests/conformance")
	_ = filepath.WalkDir(root, func(path string, entry os.DirEntry, err error) error {
		if err != nil || entry.IsDir() || !strings.HasSuffix(entry.Name(), ".scon") {
			return nil
		}
		data, err := os.ReadFile(path)
		if err == nil && utf8.Valid(data) {
			f.Add(string(data))
		}
		return nil
	})
}
