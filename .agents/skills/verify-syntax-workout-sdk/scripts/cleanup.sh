#!/usr/bin/env bash
source "$(dirname "$0")/lib.sh"
use_run "$1"
rm -rf -- "$work"
