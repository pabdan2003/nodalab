#!/bin/sh
# Run from a freshly unpacked ngspice 47 source tree (MSYS2 UCRT64 on Windows).
set -eu
./configure --without-x --with-readline=no --with-fftw3=no --disable-openmp \
    --enable-xspice --disable-klu --enable-osdi --prefix=/nonexistent
# Only the CLI is shipped. Omit the loadable example code models (icm).
sed '/^SUBDIRS = /s/ cmpp icm / cmpp /' src/xspice/Makefile > src/xspice/Makefile.tmp
mv src/xspice/Makefile.tmp src/xspice/Makefile
make -C src -j8
