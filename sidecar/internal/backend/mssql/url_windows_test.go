package mssql

import (
	"testing"

	"github.com/microsoft/go-mssqldb/integratedauth"
	"github.com/microsoft/go-mssqldb/integratedauth/winsspi"

	"sidecar/internal/backend"
)

// Windows itself accepts the settings and starts a sign-in; no server needed.
func TestWindowsAuthStartsSSPI(t *testing.T) {
	c := parse(t, backend.Config{Host: "127.0.0.1", Port: 50123, WindowsAuth: true, ServerSPN: "MSSQLSvc/db.corp:1433"})
	auth, err := integratedauth.GetIntegratedAuthenticator(c)
	if err != nil {
		t.Fatal(err)
	}
	a, ok := auth.(*winsspi.Auth)
	if !ok || a.Service != "MSSQLSvc/db.corp:1433" || a.UserName != "" {
		t.Fatalf("authenticator %T for the wrong service or user", auth)
	}
	token, err := a.InitialBytes()
	if err != nil || len(token) == 0 {
		t.Fatalf("%d bytes, %v", len(token), err)
	}
	a.Free()
}
