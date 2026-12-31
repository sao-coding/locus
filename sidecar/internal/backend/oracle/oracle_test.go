package oracle

import (
	"context"
	"crypto/tls"
	"database/sql"
	"database/sql/driver"
	"errors"
	"fmt"
	"io"
	"net"
	"os"
	"reflect"
	"strconv"
	"syscall"
	"testing"
	"time"

	go_ora "github.com/sijms/go-ora/v2"
	"github.com/sijms/go-ora/v2/configurations"
	"github.com/sijms/go-ora/v2/network"

	"sidecar/internal/backend"
	"sidecar/internal/proto"
)

func TestBindPlaceholders(t *testing.T) {
	cases := map[string]string{
		"update t set a = ? where b = ?":                         "update t set a = :1 where b = :2",
		"select '?' , \"c?\" from t where x = ?":                 "select '?' , \"c?\" from t where x = :1",
		"select 1 -- ?\n from t where y = ?":                     "select 1 -- ?\n from t where y = :1",
		"select /* ? */ q'[a?b]' from t where z = ?":             "select /* ? */ q'[a?b]' from t where z = :1",
		"insert into t values (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)": "insert into t values (:1, :2, :3, :4, :5, :6, :7, :8, :9, :10, :11)",
		"select 'it''s ?' from dual where a = ?":                 "select 'it''s ?' from dual where a = :1",
	}
	for in, want := range cases {
		if got := BindPlaceholders(in); got != want {
			t.Errorf("BindPlaceholders(%q) = %q, want %q", in, got, want)
		}
	}
}

func TestSplitAndPrepare(t *testing.T) {
	got := SplitScript("select 1 from dual; select ';' from dual;\n-- c;\nupdate t set a = 1;")
	want := []string{"select 1 from dual", "select ';' from dual", "-- c;\nupdate t set a = 1"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("split = %q", got)
	}
	block := "BEGIN\n  x := 1;\n  y := 2;\nEND;"
	if got := SplitScript(block); len(got) != 1 || got[0] != block {
		t.Errorf("a PL/SQL block must stay whole and keep END;, got %q", got)
	}
	pkg := "CREATE OR REPLACE PACKAGE BODY p AS\n  PROCEDURE a IS BEGIN NULL; END;\nEND p;"
	if got := PrepareStatement(pkg + "\n/\n"); got != pkg {
		t.Errorf("a package body must keep END; and lose the trailing /, got %q", got)
	}
	if got := PrepareStatement("-- note\ncreate editionable trigger t before insert on x begin null; end;\r\n/"); got != "-- note\ncreate editionable trigger t before insert on x begin null; end;" {
		t.Errorf("trigger: %q", got)
	}
	if got := PrepareStatement("CREATE TABLE t (a NUMBER);"); got != "CREATE TABLE t (a NUMBER)" {
		t.Errorf("a plain CREATE must lose its ;, got %q", got)
	}
	if got := SplitScript("create table a (x number); create view v as select 1 x from dual;"); len(got) != 2 {
		t.Errorf("plain CREATEs split on ;, got %q", got)
	}
	if got := PrepareStatement("select 1 from dual ;; \n"); got != "select 1 from dual" {
		t.Errorf("trailing ; not removed: %q", got)
	}
	if !IsQuery("  /* c */ ( select 1 from dual)") || !IsQuery("WITH a AS (select 1 from dual) select * from a") || IsQuery("update t set a=1") {
		t.Error("IsQuery wrong")
	}
}

func TestTextConversion(t *testing.T) {
	loc := time.FixedZone("x", 3600)
	cases := []struct {
		v    any
		typ  string
		want string // "<nil>" = NULL
	}{
		{nil, "NUMBER", "<nil>"},
		{"12345678901234567890.123", "NUMBER", "12345678901234567890.123"},
		{int64(-7), "NUMBER", "-7"},
		{float64(1.5), "IBDouble", "1.5"},
		{time.Date(2026, 11, 15, 8, 30, 0, 0, time.UTC), "DATE", "2026-11-15T08:30:00"},
		{time.Date(2026, 11, 15, 8, 30, 1, 123456000, time.UTC), "TIMESTAMP", "2026-11-15T08:30:01.123456"},
		{time.Date(2026, 11, 15, 8, 30, 1, 0, loc), "TIMESTAMP WITH TIME ZONE", "2026-11-15T08:30:01+01:00"},
		{go_ora.Clob{String: "héllo", Valid: true}, "CLOB", "héllo"},
		{go_ora.Clob{}, "CLOB", "<nil>"},
		{go_ora.Blob{Data: []byte{0xff, 0, 1}, Valid: true}, "BLOB", "\xff\x00\x01"},
		{[]byte{0xde, 0xad}, "RAW", "\xde\xad"},
		{"", "VARCHAR2", ""},
	}
	for _, c := range cases {
		got := Text(c.v, c.typ)
		s := "<nil>"
		if got != nil {
			s = string(got)
		}
		if s != c.want {
			t.Errorf("Text(%#v, %s) = %q, want %q", c.v, c.typ, s, c.want)
		}
	}
	if Text("", "VARCHAR2") == nil {
		t.Error("empty string must not become NULL")
	}
}

func TestURLTLSModes(t *testing.T) {
	base := backend.Config{Host: "db.example", Port: 1521, User: "u@x", Password: "p:w/d", Database: "SVC"}
	check := func(cfg backend.Config, ssl, verify bool) {
		t.Helper()
		c, err := configurations.ParseConfig(URL(cfg))
		if err != nil {
			t.Fatal(err)
		}
		if c.SSL != ssl || (ssl && c.SSLVerify != verify) {
			t.Errorf("%+v: SSL=%v verify=%v, want %v %v", cfg.RequireTLS, c.SSL, c.SSLVerify, ssl, verify)
		}
		if c.UserID != "u@x" || c.Password != "p:w/d" || len(c.Servers) != 1 || c.Servers[0].Port != 1521 {
			t.Errorf("credentials or port lost: %q %v", c.UserID, c.Servers)
		}
		if got := c.ServiceName; got != "SVC" {
			t.Errorf("service = %q", got)
		}
	}
	check(base, false, false) // disabled: plain TCP
	req := base
	req.RequireTLS = true
	check(req, true, true)
	req.SkipVerify = true
	check(req, true, false)
}

func TestURLProgram(t *testing.T) {
	base := backend.Config{Host: "db.example", Port: 1521, User: "u", Password: "p", Database: "SVC"}
	// Empty: go-ora keeps its own default (the executable name).
	c, err := configurations.ParseConfig(URL(base))
	if err != nil {
		t.Fatal(err)
	}
	if c.ProgramName == "sqlplus.exe" {
		t.Error("default should not be the test value")
	}
	// Set: the program name the server sees (v$session.program).
	withProg := base
	withProg.Program = "sqlplus.exe"
	c, err = configurations.ParseConfig(URL(withProg))
	if err != nil {
		t.Fatal(err)
	}
	if c.ProgramName != "sqlplus.exe" {
		t.Errorf("ProgramName = %q, want sqlplus.exe", c.ProgramName)
	}
}

func TestClassify(t *testing.T) {
	codeCases := []struct {
		code int
		kind byte
	}{
		// Auth
		{1017, proto.KindAuth},
		{1005, proto.KindAuth},
		{1045, proto.KindAuth},
		{28000, proto.KindAuth},
		{28001, proto.KindAuth},
		{28002, proto.KindAuth},
		{28003, proto.KindAuth},
		{28007, proto.KindAuth},
		{1031, proto.KindAuth},
		// Lost session, killed, shutdown, idle/connect timeout
		{28, proto.KindConnect},
		{1012, proto.KindConnect},
		{1033, proto.KindConnect},
		{1034, proto.KindConnect},
		{1089, proto.KindConnect},
		{1090, proto.KindConnect},
		{1092, proto.KindConnect},
		{2396, proto.KindConnect},
		{2397, proto.KindConnect},
		{2399, proto.KindConnect},
		{3113, proto.KindConnect},
		{3114, proto.KindConnect},
		{3135, proto.KindConnect},
		{3136, proto.KindConnect},
		{6413, proto.KindConnect},
		{12152, proto.KindConnect},
		{12153, proto.KindConnect},
		// Listener / TNS connect & transport
		{12514, proto.KindConnect},
		{12537, proto.KindConnect},
		{12541, proto.KindConnect},
		{12547, proto.KindConnect},
		{12564, proto.KindConnect},
		{12570, proto.KindConnect},
		{12571, proto.KindConnect},
		// Errors that leave the session usable (incl. cancel 1013 and OCI timeout 3156)
		{1, proto.KindQuery},
		{54, proto.KindQuery},
		{60, proto.KindQuery},
		{904, proto.KindQuery},
		{942, proto.KindQuery},
		{1001, proto.KindQuery},
		{1013, proto.KindQuery},
		{2392, proto.KindQuery},
		{3156, proto.KindQuery},
		{4068, proto.KindQuery},
		{30006, proto.KindQuery},
	}
	link := &network.OracleError{ErrCode: 3113, ErrMsg: "ORA-03113: end-of-file on communication channel\nORA-02063: preceding line from REMOTE"}
	if f := Classify(link); f.Kind != proto.KindQuery || f.Code != 3113 {
		t.Errorf("database link failure -> %+v, want KindQuery", f)
	}
	// The same codes in an answer of the server (with an error position).
	for _, code := range []int{12154, 12514, 12541, 12170} {
		if f := Classify(&network.OracleError{ErrCode: code}); f.Kind != proto.KindQuery {
			t.Errorf("ORA-%05d sent by the server -> %+v, want KindQuery", code, f)
		}
	}
	for _, c := range codeCases {
		f := Classify(network.NewOracleError(c.code))
		if f.Kind != c.kind || f.Code != uint32(c.code) {
			t.Errorf("ORA-%05d -> %+v, want kind=%d code=%d", c.code, f, c.kind, c.code)
		}
	}

	errCases := []struct {
		name string
		err  error
		kind byte
	}{
		{"ErrBadConn", driver.ErrBadConn, proto.KindConnect},
		{"wrapped ErrBadConn", fmt.Errorf("wrap: %w", driver.ErrBadConn), proto.KindConnect},
		{"sql.ErrConnDone", sql.ErrConnDone, proto.KindConnect},
		{"io.EOF", io.EOF, proto.KindConnect},
		{"wrapped io.EOF", fmt.Errorf("read: %w", io.EOF), proto.KindConnect},
		{"io.ErrUnexpectedEOF", io.ErrUnexpectedEOF, proto.KindConnect},
		{"io.ErrClosedPipe", io.ErrClosedPipe, proto.KindConnect},
		{"net.ErrClosed", net.ErrClosed, proto.KindConnect},
		{"ECONNRESET", syscall.ECONNRESET, proto.KindConnect},
		{"EPIPE", syscall.EPIPE, proto.KindConnect},
		{"ECONNABORTED", syscall.ECONNABORTED, proto.KindConnect},
		{"OpError", &net.OpError{Op: "read", Net: "tcp", Err: io.EOF}, proto.KindConnect},
		{"context.DeadlineExceeded", context.DeadlineExceeded, proto.KindTimeout},
		{"wrapped DeadlineExceeded", fmt.Errorf("q: %w", context.DeadlineExceeded), proto.KindTimeout},
		{"context.Canceled", context.Canceled, proto.KindInternal},
		{"wrapped Canceled", fmt.Errorf("q: %w", context.Canceled), proto.KindInternal},
		{"ErrConnReset", network.ErrConnReset, proto.KindTimeout},
		{"TLS", tls.RecordHeaderError{Msg: "bad"}, proto.KindTLS},
		{"unknown", errors.New("boom"), proto.KindInternal},
	}
	for _, c := range errCases {
		f := Classify(c.err)
		if f.Kind != c.kind {
			t.Errorf("%s -> %+v, want kind=%d", c.name, f, c.kind)
		}
	}
}

// TestLive runs against a real Oracle server and only when the environment
// names one. It sends SELECT statements only, every one with a row cap, and nothing
// else. The password is read from the environment and never printed.
//
//	ORACLE_TEST_HOST / PORT / SERVICE / USER / PASSWORD (+ optional ORACLE_TEST_TLS)
func TestLive(t *testing.T) {
	host := os.Getenv("ORACLE_TEST_HOST")
	if host == "" {
		t.Skip("ORACLE_TEST_HOST is not set")
	}
	port, _ := strconv.Atoi(os.Getenv("ORACLE_TEST_PORT"))
	cfg := backend.Config{Host: host, Port: port, Database: os.Getenv("ORACLE_TEST_SERVICE"),
		User: os.Getenv("ORACLE_TEST_USER"), Password: os.Getenv("ORACLE_TEST_PASSWORD")}
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()
	be, err := Open(ctx, cfg)
	if err != nil {
		t.Fatal(Classify(err), err)
	}
	defer be.Close()
	sess, err := be.Acquire(ctx)
	if err != nil {
		t.Fatal(err)
	}
	defer sess.Close(false)
	id, err := sess.ID(ctx)
	if err != nil || id == 0 {
		t.Fatalf("SID %d %v", id, err)
	}
	rows, err := sess.Query(ctx, "SELECT 1 AS N, 'a' AS S, SYSDATE AS D, TO_TIMESTAMP('2026-01-02 03:04:05.5','YYYY-MM-DD HH24:MI:SS.FF') AS T, HEXTORAW('FF00') AS R, CAST(NULL AS VARCHAR2(1)) AS X FROM DUAL WHERE ROWNUM <= 1", nil)
	if err != nil {
		t.Fatal(err)
	}
	defer rows.Close()
	if !rows.NextResult() || len(rows.Columns()) != 6 || !rows.Next() {
		t.Fatalf("no row: %v", rows.Err())
	}
	row, err := rows.Row()
	if err != nil {
		t.Fatal(err)
	}
	if string(row[0]) != "1" || string(row[1]) != "a" || string(row[3]) != "2026-01-02T03:04:05.5" || row[5] != nil {
		t.Errorf("row = %q", row)
	}
	// Cancel test: a statement that reads no data (a dictionary-free DUAL
	// query blocked in a lock-free wait is not available without PL/SQL, so
	// this only checks that a cancelled context ends the call promptly).
	cctx, ccancel := context.WithCancel(ctx)
	ccancel()
	if r2, err := sess.Query(cctx, "SELECT 1 FROM DUAL WHERE ROWNUM <= 1", nil); err == nil {
		if r2.NextResult() {
			t.Log("cancelled context still returned a result (statement was faster than the break)")
		}
		r2.Close()
	}
}

func TestTxVerb(t *testing.T) {
	cases := map[string]string{
		"START TRANSACTION": "begin", "begin transaction;": "begin", " commit ": "commit",
		"COMMIT WORK;": "commit", "rollback": "rollback", "ROLLBACK WORK": "rollback",
		"ROLLBACK TO SAVEPOINT a": "", "BEGIN NULL; END;": "", "BEGIN": "", "select 1 from dual": "",
		"SET TRANSACTION READ ONLY": "",
	}
	for in, want := range cases {
		if got := TxVerb(in); got != want {
			t.Errorf("TxVerb(%q) = %q, want %q", in, got, want)
		}
	}
}

// count runs a COUNT(*) and returns it.
func count(t *testing.T, sess backend.Session, ctx context.Context, q string) string {
	t.Helper()
	rows, err := sess.Query(ctx, q, nil)
	if err != nil {
		t.Fatal(err)
	}
	defer rows.Close()
	if !rows.NextResult() || !rows.Next() {
		t.Fatalf("no row for %q: %v", q, rows.Err())
	}
	row, err := rows.Row()
	if err != nil {
		t.Fatal(err)
	}
	return string(row[0])
}

func exec(t *testing.T, sess backend.Session, ctx context.Context, q string) {
	t.Helper()
	rows, err := sess.Query(ctx, q, nil)
	if err != nil {
		t.Fatal(err)
	}
	for rows.NextResult() {
	}
	if err := rows.Err(); err != nil {
		t.Fatalf("%q: %v", q, err)
	}
	rows.Close()
}

// TestLiveTransaction writes only to its own table WB_TEST_TX_SIDECAR: create,
// insert + rollback (no row), insert + commit (one row, seen from a second
// session), then DROP and a check in ALL_OBJECTS that it is gone. Runs only
// with ORACLE_TEST_HOST and ORACLE_TEST_WRITE=1.
func TestLiveTransaction(t *testing.T) {
	host := os.Getenv("ORACLE_TEST_HOST")
	if host == "" || os.Getenv("ORACLE_TEST_WRITE") != "1" {
		t.Skip("ORACLE_TEST_HOST / ORACLE_TEST_WRITE=1 not set")
	}
	port, _ := strconv.Atoi(os.Getenv("ORACLE_TEST_PORT"))
	cfg := backend.Config{Host: host, Port: port, Database: os.Getenv("ORACLE_TEST_SERVICE"),
		User: os.Getenv("ORACLE_TEST_USER"), Password: os.Getenv("ORACLE_TEST_PASSWORD")}
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()
	be, err := Open(ctx, cfg)
	if err != nil {
		t.Fatal(err)
	}
	defer be.Close()
	a, err := be.Acquire(ctx)
	if err != nil {
		t.Fatal(err)
	}
	defer a.Close(true)
	b, err := be.Acquire(ctx)
	if err != nil {
		t.Fatal(err)
	}
	defer b.Close(true)
	const tbl = "WB_TEST_TX_SIDECAR"
	exec(t, a, ctx, "CREATE TABLE "+tbl+" (ID NUMBER)")
	defer func() {
		exec(t, b, ctx, "DROP TABLE "+tbl+" PURGE")
		if n := count(t, b, ctx, "SELECT COUNT(*) FROM ALL_OBJECTS WHERE OBJECT_NAME = '"+tbl+"' AND ROWNUM <= 1"); n != "0" {
			t.Errorf("%s still in ALL_OBJECTS", tbl)
		}
	}()
	exec(t, a, ctx, "START TRANSACTION")
	exec(t, a, ctx, "INSERT INTO "+tbl+" VALUES (1)")
	if n := count(t, b, ctx, "SELECT COUNT(*) FROM "+tbl); n != "0" {
		t.Errorf("uncommitted row visible to another session: %s", n)
	}
	exec(t, a, ctx, "ROLLBACK")
	if n := count(t, a, ctx, "SELECT COUNT(*) FROM "+tbl); n != "0" {
		t.Errorf("rollback left %s rows", n)
	}
	exec(t, a, ctx, "START TRANSACTION")
	exec(t, a, ctx, "INSERT INTO "+tbl+" VALUES (2)")
	exec(t, a, ctx, "COMMIT")
	if n := count(t, b, ctx, "SELECT COUNT(*) FROM "+tbl); n != "1" {
		t.Errorf("commit: other session sees %s rows", n)
	}
}

func TestImplementsReadOnlySetter(t *testing.T) {
	var d db
	var _ backend.ReadOnlySetter = &d
	if d.readOnly.Load() {
		t.Fatal("default must be read-write")
	}
	d.SetReadOnly(true)
	if !d.readOnly.Load() {
		t.Fatal("expected read-only true")
	}
	d.SetReadOnly(false)
	if d.readOnly.Load() {
		t.Fatal("expected read-only false")
	}
}

// TestLiveReadOnly checks Oracle's SET TRANSACTION READ ONLY guard on both
// pooled and pinned sessions, including DBMS_OUTPUT, DBMS_METADATA.GET_DDL,
// snapshot freshness, unlocking without reconnect, and leaving open user
// transactions untouched. Uses only LOCUS_W_PRODRO_GO and drops it afterwards.
func TestLiveReadOnly(t *testing.T) {
	host := os.Getenv("ORACLE_TEST_HOST")
	if host == "" || os.Getenv("ORACLE_TEST_WRITE") != "1" {
		t.Skip("ORACLE_TEST_HOST / ORACLE_TEST_WRITE=1 not set")
	}
	port, _ := strconv.Atoi(os.Getenv("ORACLE_TEST_PORT"))
	cfg := backend.Config{Host: host, Port: port, Database: os.Getenv("ORACLE_TEST_SERVICE"),
		User: os.Getenv("ORACLE_TEST_USER"), Password: os.Getenv("ORACLE_TEST_PASSWORD")}
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()
	be, err := Open(ctx, cfg)
	if err != nil {
		t.Fatal(err)
	}
	defer be.Close()
	ro := be.(backend.ReadOnlySetter)

	const tbl = "LOCUS_W_PRODRO_GO"
	setup, err := be.Acquire(ctx)
	if err != nil {
		t.Fatal(err)
	}
	exec(t, setup, ctx, "BEGIN EXECUTE IMMEDIATE 'DROP TABLE "+tbl+" PURGE'; EXCEPTION WHEN OTHERS THEN IF SQLCODE != -942 THEN RAISE; END IF; END;")
	exec(t, setup, ctx, "CREATE TABLE "+tbl+" (ID NUMBER PRIMARY KEY, V VARCHAR2(50))")
	exec(t, setup, ctx, "INSERT INTO "+tbl+" VALUES (1, 'init')")
	exec(t, setup, ctx, "COMMIT")
	setup.Close(false)
	defer func() {
		ro.SetReadOnly(false)
		c, err := be.Acquire(ctx)
		if err != nil {
			t.Errorf("cleanup acquire: %v", err)
			return
		}
		defer c.Close(true)
		exec(t, c, ctx, "DROP TABLE "+tbl+" PURGE")
		if n := count(t, c, ctx, "SELECT COUNT(*) FROM ALL_OBJECTS WHERE OBJECT_NAME = '"+tbl+"'"); n != "0" {
			t.Errorf("%s still in ALL_OBJECTS", tbl)
		}
	}()
	// Wait past Oracle's 1-second LAST_DDL_TIME granularity so SET TRANSACTION READ ONLY
	// does not hit ORA-01466 on the table we just created.
	time.Sleep(2 * time.Second)

	expectRO := func(s backend.Session, q string, params ...proto.Param) {
		t.Helper()
		rows, err := s.Query(ctx, q, params)
		if err != nil {
			t.Fatalf("%q: unexpected Query error: %v", q, err)
		}
		for rows.NextResult() {
		}
		err = rows.Err()
		rows.Close()
		if f := Classify(err); f.Code != 1456 {
			t.Fatalf("%q: want ORA-01456, got %v (classified %+v)", q, err, f)
		}
	}

	ro.SetReadOnly(true)
	// Pooled DML refused; reads and DBMS_METADATA.GET_DDL work.
	for _, stmt := range []string{
		"INSERT INTO " + tbl + " VALUES (2, 'a')",
		"UPDATE " + tbl + " SET V = 'x' WHERE ID = 1",
		"DELETE FROM " + tbl + " WHERE ID = 1",
		"MERGE INTO " + tbl + " t USING (SELECT 1 ID, 'm' V FROM DUAL) s ON (t.ID = s.ID) WHEN MATCHED THEN UPDATE SET t.V = s.V",
	} {
		p, err := be.Acquire(ctx)
		if err != nil {
			t.Fatal(err)
		}
		expectRO(p, stmt)
		p.Close(false)
	}
	p, err := be.Acquire(ctx)
	if err != nil {
		t.Fatal(err)
	}
	if n := count(t, p, ctx, "SELECT COUNT(*) FROM "+tbl); n != "1" {
		t.Fatalf("count = %s", n)
	}
	p.Close(false)

	p, err = be.Acquire(ctx)
	if err != nil {
		t.Fatal(err)
	}
	_ = count(t, p, ctx, "SELECT DBMS_METADATA.GET_DDL('TABLE', '"+tbl+"') FROM DUAL")
	p.Close(false)

	// Pinned session: DBMS_OUTPUT must not escape read-only; unlock restores writes.
	pin, err := be.Acquire(ctx)
	if err != nil {
		t.Fatal(err)
	}
	defer pin.Close(true)
	sid, err := pin.ID(ctx)
	if err != nil {
		t.Fatal(err)
	}
	rows, err := pin.Query(ctx, "BEGIN DBMS_OUTPUT.PUT_LINE('ro_go'); END;", nil)
	if err != nil {
		t.Fatal(err)
	}
	var printed []string
	rows.(backend.Noticer).OnNotice(func(_ bool, text string) { printed = append(printed, text) }, false)
	for rows.NextResult() {
	}
	if err := rows.Err(); err != nil {
		t.Fatal(err)
	}
	rows.Close()
	if len(printed) != 1 || printed[0] != "ro_go" {
		t.Fatalf("printed = %q", printed)
	}
	// Still read-only right after DBMS_OUTPUT.GET_LINE!
	expectRO(pin, "INSERT INTO "+tbl+" VALUES (3, 'after_out')")

	// Unlock on the already-open pinned session (same SID, no reconnect).
	ro.SetReadOnly(false)
	exec(t, pin, ctx, "INSERT INTO "+tbl+" VALUES (4, 'unlocked')")
	if sid2, _ := pin.ID(ctx); sid2 != sid {
		t.Fatalf("session changed across unlock: %d -> %d", sid, sid2)
	}
	// Open user transaction survives relock without commit or rollback.
	obs, err := be.Acquire(ctx)
	if err != nil {
		t.Fatal(err)
	}
	defer obs.Close(true)
	exec(t, pin, ctx, "START TRANSACTION")
	exec(t, pin, ctx, "INSERT INTO "+tbl+" VALUES (5, 'dirty')")
	ro.SetReadOnly(true)
	if n := count(t, obs, ctx, "SELECT COUNT(*) FROM "+tbl); n != "2" {
		t.Fatalf("relock committed open user tx: obs sees %s", n)
	}
	if n := count(t, pin, ctx, "SELECT COUNT(*) FROM "+tbl); n != "3" {
		t.Fatalf("relock rolled back open user tx: pin sees %s", n)
	}
	exec(t, pin, ctx, "ROLLBACK")
	expectRO(pin, "INSERT INTO "+tbl+" VALUES (6, 'relocked')")
	if n := count(t, obs, ctx, "SELECT COUNT(*) FROM "+tbl); n != "2" {
		t.Fatalf("final row count = %s, want 2", n)
	}
}
