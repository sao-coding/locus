package oracle

import (
	"context"
	"os"
	"strconv"
	"testing"
	"time"

	"sidecar/internal/backend"
)

func TestTypeName(t *testing.T) {
	for driver, want := range map[string]string{
		"NCHAR": "VARCHAR2", "CHAR": "CHAR", "NUMBER": "NUMBER", "DATE": "DATE", "RAW": "RAW",
		"LongRaw": "BLOB", "OCIBlobLocator": "BLOB", "TimeStampDTY": "TIMESTAMP", "LONG": "LONG",
	} {
		if got := TypeName(driver); got != want {
			t.Errorf("TypeName(%q) = %q, want %q", driver, got, want)
		}
	}
}

// TestLiveTypeNames reads one value of each type from a real server; it needs
// the same environment as TestLive and only selects from DUAL.
func TestLiveTypeNames(t *testing.T) {
	host := os.Getenv("ORACLE_TEST_HOST")
	if host == "" {
		t.Skip("ORACLE_TEST_HOST is not set")
	}
	port, _ := strconv.Atoi(os.Getenv("ORACLE_TEST_PORT"))
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()
	be, err := Open(ctx, backend.Config{Host: host, Port: port, Database: os.Getenv("ORACLE_TEST_SERVICE"),
		User: os.Getenv("ORACLE_TEST_USER"), Password: os.Getenv("ORACLE_TEST_PASSWORD")})
	if err != nil {
		t.Fatal(Classify(err), err)
	}
	defer be.Close()
	sess, err := be.Acquire(ctx)
	if err != nil {
		t.Fatal(err)
	}
	defer sess.Close(false)
	for _, c := range []struct{ expr, want string }{
		{"CAST('a' AS VARCHAR2(9))", "VARCHAR2"},
		{"CAST('a' AS CHAR(3))", "CHAR"},
		{"TO_CLOB('a')", "CLOB"},
		{"TO_BLOB(HEXTORAW('FF'))", "BLOB"},
		{"HEXTORAW('FF')", "RAW"},
		{"1.5", "NUMBER"},
		{"CAST(1.5 AS BINARY_FLOAT)", "BINARY_FLOAT"},
		{"CAST(1.5 AS BINARY_DOUBLE)", "BINARY_DOUBLE"},
		{"SYSDATE", "DATE"},
		{"CAST(SYSTIMESTAMP AS TIMESTAMP)", "TIMESTAMP"},
		{"SYSTIMESTAMP", "TIMESTAMP WITH TIME ZONE"},
		{"CAST(SYSTIMESTAMP AS TIMESTAMP WITH LOCAL TIME ZONE)", "TIMESTAMP WITH LOCAL TIME ZONE"},
		{"INTERVAL '1' DAY", "INTERVAL DAY TO SECOND"},
		{"INTERVAL '1' YEAR", "INTERVAL YEAR TO MONTH"},
		{"ROWID", "ROWID"},
		{"XMLTYPE('<a/>')", "XMLTYPE"},
	} {
		rows, err := sess.Query(ctx, "SELECT "+c.expr+" AS X FROM DUAL", nil)
		if err != nil {
			t.Fatal(c.expr, err)
		}
		if !rows.NextResult() || len(rows.Columns()) != 1 {
			t.Fatalf("%s: no result: %v", c.expr, rows.Err())
		}
		if got := rows.Columns()[0].Type; got != c.want {
			t.Errorf("%s: type %q, want %q", c.expr, got, c.want)
		}
		rows.Close()
	}
}
