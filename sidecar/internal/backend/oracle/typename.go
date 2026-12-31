package oracle

import go_ora "github.com/sijms/go-ora/v2"

// typeNames maps the driver's protocol names to the names Oracle uses in SQL.
//
// The driver does not say whether a text column uses the national character
// set, so NVARCHAR2, NCHAR and NCLOB read as VARCHAR2, CHAR and CLOB.
var typeNames = map[string]string{
	go_ora.NCHAR.String():            "VARCHAR2",
	go_ora.VARCHAR.String():          "VARCHAR2",
	go_ora.CHARZ.String():            "CHAR",
	go_ora.OCIClobLocator.String():   "CLOB",
	go_ora.OCIBlobLocator.String():   "BLOB",
	go_ora.LongVarChar.String():      "CLOB", // a CLOB fetched with its row
	go_ora.LongRaw.String():          "BLOB", // a BLOB fetched with its row, or LONG RAW
	go_ora.OCIFileLocator.String():   "BFILE",
	go_ora.IBFloat.String():          "BINARY_FLOAT",
	go_ora.IBDouble.String():         "BINARY_DOUBLE",
	go_ora.TimeStampDTY.String():     "TIMESTAMP",
	go_ora.TimeStampTZ_DTY.String():  "TIMESTAMP WITH TIME ZONE",
	go_ora.TIMESTAMPTZ.String():      "TIMESTAMP WITH TIME ZONE",
	go_ora.TimeStampLTZ_DTY.String(): "TIMESTAMP WITH LOCAL TIME ZONE",
	go_ora.TimeStampeLTZ.String():    "TIMESTAMP WITH LOCAL TIME ZONE",
	go_ora.IntervalYM_DTY.String():   "INTERVAL YEAR TO MONTH",
	go_ora.IntervalYM.String():       "INTERVAL YEAR TO MONTH",
	go_ora.IntervalDS_DTY.String():   "INTERVAL DAY TO SECOND",
	go_ora.IntervalDS.String():       "INTERVAL DAY TO SECOND",
	go_ora.OCIXMLType.String():       "XMLTYPE",
	go_ora.XMLType.String():          "XMLTYPE",
	go_ora.JSON.String():             "JSON",
	go_ora.VECTOR.String():           "VECTOR",
	go_ora.Boolean.String():          "BOOLEAN",
}

// TypeName is the SQL name of a result column's type; a name without a
// mapping (NUMBER, DATE, RAW, ...) is already the SQL one.
func TypeName(driver string) string {
	if n, ok := typeNames[driver]; ok {
		return n
	}
	return driver
}
