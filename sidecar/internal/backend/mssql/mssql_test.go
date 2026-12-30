package mssql

import (
	"context"
	"crypto/tls"
	"database/sql"
	"database/sql/driver"
	"errors"
	"fmt"
	"io"
	"net"
	"syscall"
	"testing"

	mssqldb "github.com/microsoft/go-mssqldb"

	"sidecar/internal/proto"
)

func TestClassify(t *testing.T) {
	codeCases := []struct {
		name string
		err  mssqldb.Error
		kind byte
	}{
		// Auth
		{"login failed", mssqldb.Error{Number: 18456, Class: 14}, proto.KindAuth},
		{"untrusted domain", mssqldb.Error{Number: 18452, Class: 14}, proto.KindAuth},
		{"account disabled", mssqldb.Error{Number: 18486, Class: 14}, proto.KindAuth},
		{"password expired", mssqldb.Error{Number: 18487, Class: 14}, proto.KindAuth},
		{"password must change", mssqldb.Error{Number: 18488, Class: 14}, proto.KindAuth},
		{"cannot open db", mssqldb.Error{Number: 4060, Class: 11}, proto.KindAuth},
		// Lost / killed / shutdown / transport
		{"kill state", mssqldb.Error{Number: 596, Class: 21}, proto.KindConnect},
		{"kill state no class", mssqldb.Error{Number: 596}, proto.KindConnect},
		{"shutdown", mssqldb.Error{Number: 6005, Class: 14}, proto.KindConnect},
		{"service paused", mssqldb.Error{Number: 17142, Class: 14}, proto.KindConnect},
		{"azure 40143", mssqldb.Error{Number: 40143, Class: 20}, proto.KindConnect},
		{"azure 40197", mssqldb.Error{Number: 40197, Class: 20}, proto.KindConnect},
		{"azure 40613", mssqldb.Error{Number: 40613, Class: 20}, proto.KindConnect},
		{"transport 64", mssqldb.Error{Number: 64, Class: 20}, proto.KindConnect},
		{"transport 233", mssqldb.Error{Number: 233, Class: 20}, proto.KindConnect},
		{"winsock 10053", mssqldb.Error{Number: 10053, Class: 20}, proto.KindConnect},
		{"winsock 10054", mssqldb.Error{Number: 10054, Class: 20}, proto.KindConnect},
		{"winsock 10060", mssqldb.Error{Number: 10060, Class: 20}, proto.KindConnect},
		// A linked server that is unreachable leaves this session usable
		{"linked server 10054", mssqldb.Error{Number: 10054, Class: 16}, proto.KindQuery},
		{"linked server 10060", mssqldb.Error{Number: 10060, Class: 16}, proto.KindQuery},
		// Any severity >= 20 is fatal in SQL Server
		{"fatal class 20", mssqldb.Error{Number: 50000, Class: 20}, proto.KindConnect},
		{"fatal class 22", mssqldb.Error{Number: 605, Class: 22}, proto.KindConnect},
		// Errors that leave the session usable
		{"tx aborted notice 0", mssqldb.Error{Number: 0, Class: 0, Message: "server does not have an active transaction"}, proto.KindQuery},
		{"syntax 102", mssqldb.Error{Number: 102, Class: 15}, proto.KindQuery},
		{"insert cols 109", mssqldb.Error{Number: 109, Class: 15}, proto.KindQuery},
		{"invalid object 208", mssqldb.Error{Number: 208, Class: 16}, proto.KindQuery},
		{"deadlock 1205", mssqldb.Error{Number: 1205, Class: 13}, proto.KindQuery},
		{"lock timeout 1222", mssqldb.Error{Number: 1222, Class: 16}, proto.KindQuery},
		{"pk violation 2627", mssqldb.Error{Number: 2627, Class: 14}, proto.KindQuery},
		{"abort 3980", mssqldb.Error{Number: 3980, Class: 16}, proto.KindQuery},
		{"no such spid 6106", mssqldb.Error{Number: 6106, Class: 16}, proto.KindQuery},
		{"div zero 8134", mssqldb.Error{Number: 8134, Class: 16}, proto.KindQuery},
		{"raiserror 16", mssqldb.Error{Number: 50000, Class: 16}, proto.KindQuery},
	}
	for _, c := range codeCases {
		f := Classify(c.err)
		if f.Kind != c.kind || f.Code != uint32(c.err.Number) {
			t.Errorf("%s (%d, class %d) -> %+v, want kind=%d code=%d", c.name, c.err.Number, c.err.Class, f, c.kind, c.err.Number)
		}
		// located() wraps in placed; classification must stay identical.
		pl := located(mssqldb.Error{Number: c.err.Number, Class: c.err.Class, LineNo: 3})
		if pf := Classify(pl); pf != f {
			t.Errorf("placed %s -> %+v, want %+v", c.name, pf, f)
		}
	}

	// ServerError wraps mssqldb.Error and always means the connection was severed.
	// Build it via errors.As-compatible wrapper? ServerError's field is unexported,
	// so exercise it through a zero ServerError.
	var zeroSE mssqldb.ServerError
	if f := Classify(zeroSE); f.Kind != proto.KindConnect {
		t.Errorf("ServerError -> %+v, want KindConnect", f)
	}
	if f := Classify(fmt.Errorf("wrap: %w", zeroSE)); f.Kind != proto.KindConnect {
		t.Errorf("wrapped ServerError -> %+v, want KindConnect", f)
	}
	if f := Classify(mssqldb.StreamError{InnerError: io.EOF}); f.Kind != proto.KindConnect {
		t.Errorf("StreamError -> %+v, want KindConnect", f)
	}
	if f := Classify(mssqldb.StreamError{InnerError: errors.New("bad tds")}); f.Kind != proto.KindConnect {
		t.Errorf("StreamError (generic) -> %+v, want KindConnect", f)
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
		{"unable to open tcp", errors.New("unable to open tcp connection with host"), proto.KindConnect},
		{"login error", errors.New("login error: EOF"), proto.KindConnect},
		{"context.DeadlineExceeded", context.DeadlineExceeded, proto.KindTimeout},
		{"wrapped DeadlineExceeded", fmt.Errorf("q: %w", context.DeadlineExceeded), proto.KindTimeout},
		{"context.Canceled", context.Canceled, proto.KindInternal},
		{"wrapped Canceled", fmt.Errorf("q: %w", context.Canceled), proto.KindInternal},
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
