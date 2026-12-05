#!/bin/bash
# Update dependencies for each Cargo manifest in the tree.
find . -type d \( -name target -o -name .git \) -prune -o \
  -type f -name Cargo.toml \
  -exec cargo update --manifest-path {} \;
