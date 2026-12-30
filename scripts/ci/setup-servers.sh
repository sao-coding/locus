#!/usr/bin/env bash
# Starts the servers of the integration tests on Linux, in containers on 127.0.0.1: MariaDB, MySQL,
# PostgreSQL and Redis, with the users and tables the setup-*.ps1 scripts create on Windows. Exports
# BENCH_DSN, MYSQL_TEST_DSN, REDIS_URL and PG_TEST_* to the next workflow steps, or locally to
# .ci-tools/ci.env. Needs Docker, and pwsh for gen-fixtures.ps1.
#   scripts/ci/setup-servers.sh        start (replaces the containers of an earlier run)
#   scripts/ci/setup-servers.sh stop   remove them
set -euo pipefail
cd "$(dirname "$0")/../.."

names=(locus-ci-mariadb locus-ci-mysql locus-ci-postgres locus-ci-redis)
docker rm -fv "${names[@]}" >/dev/null 2>&1 || true
[ "${1:-}" = stop ] && exit

mkdir -p .ci-tools/fixtures
fx=$PWD/.ci-tools/fixtures
pwsh -NoProfile scripts/ci/gen-fixtures.ps1 -OutDir "$fx"

pw=$(openssl rand -hex 16)
if [ -n "${GITHUB_ENV:-}" ]; then
  echo "::add-mask::$pw"
  out=$GITHUB_ENV
else
  out=.ci-tools/ci.env
  : > "$out"
  chmod 600 "$out"
fi

# --network host: the tests check the client address (bench@127.0.0.1), which a mapped port changes.
docker run -d --name locus-ci-mariadb --network host -v "$fx:/fx:ro" \
  -e MARIADB_ROOT_PASSWORD="$pw" -e MARIADB_ROOT_HOST=127.0.0.1 \
  mariadb:11.8.10 --port=3307 --bind-address=127.0.0.1 --local-infile=1 >/dev/null
docker run -d --name locus-ci-mysql --network host -v "$fx:/fx:ro" \
  -e MYSQL_ROOT_PASSWORD="$pw" -e MYSQL_ROOT_HOST=127.0.0.1 \
  mysql:8.4.13 --port=3308 --bind-address=127.0.0.1 --local-infile=1 --mysqlx=OFF >/dev/null
docker run -d --name locus-ci-postgres -p 127.0.0.1:5433:5432 \
  -e POSTGRES_USER=locus_ci -e POSTGRES_PASSWORD="$pw" postgres:17.12 >/dev/null
docker run -d --name locus-ci-redis -p 127.0.0.1:6380:6379 \
  redis:8.2.1 redis-server --requirepass "$pw" --save '' >/dev/null

# until_up <what> <command...>: waits up to 2 minutes for the command to succeed.
until_up() {
  local what=$1
  shift
  for _ in $(seq 120); do
    "$@" </dev/null >/dev/null 2>&1 && return
    sleep 1
  done
  echo "$what did not start" >&2
  docker logs --tail 40 "locus-ci-$what" >&2
  exit 1
}

# sql <mariadb|mysql> <port> [client arguments]: runs statements as root. MYSQL_PWD keeps the
# password off the command line.
sql() {
  local engine=$1 port=$2
  shift 2
  docker exec -i -e MYSQL_PWD="$pw" "locus-ci-$engine" "$engine" -uroot -h127.0.0.1 -P"$port" \
    --local-infile=1 --default-character-set=utf8mb4 -N "$@"
}

# The columns of student_real come from the file's own header line.
# shellcheck disable=SC2016 # the backticks are SQL
columns=$(head -n 1 "$fx/fixtures-real/student.tsv" | tr '\t' '\n' |
  sed -E 's/^desc$/`desc` TEXT NOT NULL,/; t; s/.*/`&` VARCHAR(191) NOT NULL,/')

# load <mariadb|mysql> <port> <extra grants>
load() {
  until_up "$1" sql "$1" "$2" -e 'SELECT 1'
  sql "$1" "$2" < scripts/ci/sql/student_schema.sql
  sql "$1" "$2" < scripts/ci/sql/er-fk.sql
  sql "$1" "$2" <<SQL
CREATE TABLE bench.student_real ($columns KEY idx_userId (userId))
  ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
LOAD DATA LOCAL INFILE '/fx/fixtures/student.tsv' INTO TABLE bench.student
  CHARACTER SET utf8mb4 FIELDS TERMINATED BY '\t' LINES TERMINATED BY '\n' IGNORE 1 LINES;
LOAD DATA LOCAL INFILE '/fx/fixtures-real/student.tsv' INTO TABLE bench.student_real
  CHARACTER SET utf8mb4 FIELDS TERMINATED BY '\t' ESCAPED BY '' LINES TERMINATED BY '\n' IGNORE 1 LINES;
CREATE USER bench@'127.0.0.1' IDENTIFIED BY '$pw';
GRANT ALL ON bench.* TO bench@'127.0.0.1';
GRANT ALL ON erfk.* TO bench@'127.0.0.1';
GRANT ALL ON wbimport.* TO bench@'127.0.0.1';
GRANT ALL ON wbexport.* TO bench@'127.0.0.1';
GRANT ALL ON \`locus\_cmp\_%\`.* TO bench@'127.0.0.1';
GRANT PROCESS ON *.* TO bench@'127.0.0.1';
$3
SQL
  local rows
  rows=$(sql "$1" "$2" -e 'SELECT (SELECT COUNT(*) FROM bench.student) + (SELECT COUNT(*) FROM bench.student_real)')
  [ "$rows" = 80900 ] || { echo "$1: expected 2 x 40450 rows, got $rows" >&2; exit 1; }
  echo "$1 $(sql "$1" "$2" -e 'SELECT VERSION()') on 127.0.0.1:$2"
}
load mariadb 3307 "GRANT CONNECTION ADMIN ON *.* TO bench@'127.0.0.1'; GRANT SELECT ON mysql.proc TO bench@'127.0.0.1';"
load mysql 3308 "GRANT CONNECTION_ADMIN ON *.* TO bench@'127.0.0.1';"
# -h: the image answers on the socket already while it is still creating the database.
until_up postgres docker exec locus-ci-postgres pg_isready -h 127.0.0.1 -U locus_ci
until_up redis docker exec -e REDISCLI_AUTH="$pw" locus-ci-redis redis-cli ping

cat >> "$out" <<ENV
BENCH_DSN=mysql://bench:$pw@127.0.0.1:3307/bench
MYSQL_TEST_DSN=mysql://bench:$pw@127.0.0.1:3308/bench
LOCUS_STUDENT_TSV=$fx/fixtures-real/student.tsv
REDIS_URL=redis://:$pw@127.0.0.1:6380/0
PG_TEST_HOST=127.0.0.1
PG_TEST_PORT=5433
PG_TEST_USER=locus_ci
PG_TEST_DB=locus_ci
PG_TEST_PASSWORD=$pw
ENV
