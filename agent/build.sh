#!/bin/sh
# Builds opencraft-agent.jar with plain javac (Java 8 bytecode, no dependencies).
# The launcher embeds agent/opencraft-agent.jar, so rebuild it after editing the sources.
#   sh agent/build.sh          rebuild agent/opencraft-agent.jar
#   sh agent/build.sh --check  fail if the committed jar does not match the sources (CI)
set -e
cd "$(dirname "$0")"
rm -rf build/classes build/committed && mkdir -p build/classes
javac -encoding UTF-8 --release 8 -Xlint:-options -d build/classes $(find src/main/java -name '*.java')
if [ "$1" = "--check" ]; then
  mkdir -p build/committed
  (cd build/committed && jar xf ../../opencraft-agent.jar)
  rm -rf build/committed/META-INF
  if diff -r build/classes build/committed >/dev/null; then
    echo "agent/opencraft-agent.jar matches the sources"
  else
    diff -rq build/classes build/committed || true
    echo "agent/opencraft-agent.jar is out of date: run sh agent/build.sh and commit the jar" >&2
    exit 1
  fi
  exit 0
fi
jar cfm build/opencraft-agent.jar src/main/resources/META-INF/MANIFEST.MF -C build/classes .
cp build/opencraft-agent.jar opencraft-agent.jar
echo "built $(pwd)/opencraft-agent.jar"
