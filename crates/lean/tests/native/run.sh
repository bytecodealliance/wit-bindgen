#!/usr/bin/env bash
# Native conformance test for the Lean bridge: generates bindings for `t.wit`,
# builds them with the local Lean toolchain against a mock C implementation of
# the imports and runs a round trip through both the export and import paths.
#
# Usage: crates/lean/tests/native/run.sh [path/to/wit-bindgen]
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
bindgen=${1:-cargo run -q --manifest-path "$here/../../../../Cargo.toml" --}
prefix=$(lean --print-prefix)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
cp "$here"/{Main.lean,mock.c,t.wit} .

$bindgen lean t.wit --out-dir out >/dev/null
lean -DwarningAsError=true out/w.abi.lean
mkdir r && cp out/W.lean r/
(cd r && LEAN_PATH=$prefix/lib/lean lean -o W.olean -c W.c W.lean)
LEAN_PATH=$prefix/lib/lean:r lean -c Main.c Main.lean

# The wasm import stubs of w.c are not available natively; the mock replaces
# the imported functions.
cc -w -c -I"$prefix/include" -Iout -Dtest_lt_i_echo=real_echo -Dtest_lt_i_num=real_num -Dtest_lt_i_mp=real_mp -Dtest_lt_ri_constructor_cnt=real_a -Dtest_lt_ri_method_cnt_bump=real_b -Dtest_lt_ri_static_cnt_make=real_c -Dtest_lt_ri_twice=real_d -Dtest_lt_ri_cnt_drop_own=real_e -Dtest_lt_ri_cnt_drop_borrow=real_f -Dexports_test_lt_re_acc_new=real_g -Dexports_test_lt_re_acc_rep=real_h -Dexports_test_lt_re_acc_drop_own=real_i out/w.c -o wc.o
cc -w -fsanitize=address -I"$prefix/include" -Iout mock.c out/w_lean.c Main.c r/W.c wc.o \
  -L"$prefix/lib/lean" -lleanshared -Wl,-rpath,"$prefix/lib/lean" \
  -Wl,--unresolved-symbols=ignore-all -o t
ASAN_OPTIONS=detect_leaks=0:verify_asan_link_order=0 ./t | tee out.txt

grep -q '^hello=héllo$' out.txt
grep -q '^num=1095.5$' out.txt
grep -q '^ret x=42 y=-5 name=nm|d5-1inner|b|5|#\[aa, bb\]|65535|ok77|200tt0.250000|3$' out.txt
grep -q '^import: 95.500000 14 -5 mocked$' out.txt
grep -q '^map: 7=x! 8=y!$' out.txt
grep -q '^mapimport: 10=a,20=b$' out.txt
grep -q '^res: 105 7 105$' out.txt
grep -q '^resimport: 15 20 false dropped=13$' out.txt
echo "lean bridge native test passed"
