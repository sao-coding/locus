package mssql

import (
	"strings"
	"testing"

	"github.com/microsoft/go-mssqldb/msdsn"

	"sidecar/internal/backend"
)

func parse(t *testing.T, cfg backend.Config) msdsn.Config {
	t.Helper()
	c, err := msdsn.Parse(URL(cfg))
	if err != nil {
		t.Fatal(err)
	}
	return c
}

func TestURLSQLServerLogin(t *testing.T) {
	cfg := backend.Config{Host: "db.example", Port: 1434, User: "u@x", Password: "p:w/d", Database: "app"}
	c := parse(t, cfg)
	if c.Host != "db.example" || c.Port != 1434 || c.Database != "app" || c.User != "u@x" || c.Password != "p:w/d" {
		t.Errorf("host, port, database or login lost: %q %d %q %q", c.Host, c.Port, c.Database, c.User)
	}
	// An empty user stays what it was: no authenticator is asked for.
	cfg.User, cfg.Password = "", ""
	for _, cfg := range []backend.Config{cfg, {Host: "h", Port: 1, User: "u", ServerSPN: "x"}} {
		c = parse(t, cfg)
		if a, ok := c.Parameters["authenticator"]; ok || c.ServerSPN != "" {
			t.Errorf("a SQL Server login has authenticator %q, SPN %q", a, c.ServerSPN)
		}
	}
}

func TestURLWindowsAuth(t *testing.T) {
	// User and password are ignored, also when they are set by mistake.
	cfg := backend.Config{Host: "db.corp", Port: 1433, User: "sa", Password: "s3cret", Database: "app", WindowsAuth: true}
	if u := URL(cfg); strings.Contains(u, "s3cret") || strings.Contains(u, "@") {
		t.Errorf("credentials in %s", u)
	}
	c := parse(t, cfg)
	if c.User != "" || c.Password != "" || c.Host != "db.corp" || c.Port != 1433 || c.Database != "app" {
		t.Errorf("user %q, host %q, port %d, database %q", c.User, c.Host, c.Port, c.Database)
	}
	if c.Parameters["authenticator"] != "winsspi" {
		t.Errorf("authenticator = %q", c.Parameters["authenticator"])
	}
	if c.ServerSPN != "" {
		t.Errorf("SPN %q: the driver builds it from the host", c.ServerSPN)
	}
	// Through an SSH tunnel the host is the local end.
	cfg.Host, cfg.Port, cfg.ServerSPN = "127.0.0.1", 50123, "MSSQLSvc/db.corp:1433"
	if c = parse(t, cfg); c.ServerSPN != "MSSQLSvc/db.corp:1433" || c.Port != 50123 {
		t.Errorf("SPN %q, port %d", c.ServerSPN, c.Port)
	}
}
