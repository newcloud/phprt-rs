#!/bin/sh
B=/home/z/.cargo/target/debug/phprt
R=/home/z/testphp/phprtv3
cd /tmp/opencode/rpath
( cd b && $B --root . --resources $R install php@8.5 --sapi cli --disable-default-component all > install.log 2>&1; echo "b exit=$?" )
( cd c && $B --root . --resources $R install php@8.5 > install.log 2>&1; echo "c exit=$?" )
( cd d && $B --root . --resources $R install php@8.5 > install.log 2>&1; echo "d exit=$?" )
