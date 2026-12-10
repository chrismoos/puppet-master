#!/bin/sh
# Reads `security find-identity -v -p codesigning` and prints the hash of the
# first Developer ID Application or Apple Development identity for team $1.
set -eu
awk -v team="($1)" '
    index($0, team) && /"Developer ID Application:/ && !developer { developer = $2 }
    index($0, team) && /"Apple Development:/ && !development { development = $2 }
    END { if (developer) print developer; else if (development) print development }
'
