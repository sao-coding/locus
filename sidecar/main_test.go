package main

import "testing"

func TestConfigFromEnvAuth(t *testing.T) {
	t.Setenv("SIDECAR_DRIVER", "mssql")
	t.Setenv("SIDECAR_HOST", "127.0.0.1")
	t.Setenv("SIDECAR_PORT", "50123")
	t.Setenv("SIDECAR_AUTH", "")
	t.Setenv("SIDECAR_USER", "")
	t.Setenv("SIDECAR_PASSWORD", "")
	// An empty user does not mean the Windows account.
	if _, cfg, err := configFromEnv(); err != nil || cfg.WindowsAuth || cfg.ServerSPN != "" {
		t.Errorf("unset: windows=%v spn=%q err=%v", cfg.WindowsAuth, cfg.ServerSPN, err)
	}
	t.Setenv("SIDECAR_AUTH", "windows")
	t.Setenv("SIDECAR_SPN", "MSSQLSvc/db.corp:1433")
	if _, cfg, err := configFromEnv(); err != nil || !cfg.WindowsAuth || cfg.ServerSPN != "MSSQLSvc/db.corp:1433" {
		t.Errorf("windows: windows=%v spn=%q err=%v", cfg.WindowsAuth, cfg.ServerSPN, err)
	}
	t.Setenv("SIDECAR_AUTH", "kerberos")
	if _, _, err := configFromEnv(); err == nil {
		t.Error("an unknown SIDECAR_AUTH must fail")
	}
}
