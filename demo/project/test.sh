# Runs the test files it is given, or all of them.
failed=0
is() { if [ "$2" = "$3" ]; then echo "ok    $1"; else echo "FAIL  $1: \"$2\" is not \"$3\""; failed=1; fi; }
[ $# -gt 0 ] || set -- test/*.test.sh
for t in "$@"; do . "./$t"; done
exit $failed
