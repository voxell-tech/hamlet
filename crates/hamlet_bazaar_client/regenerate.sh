#!/bin/sh
# Writes src/client.rs and src/types.rs from openapi.json, which is
# the server's, copied from the commit in openapi.commit
# (hamlet-server, branch ian/openapi). Needs
# `cargo install oas3-gen --version 0.29.0`.
# download_package is generated only so that Package reads as well as
# writes; the app fetches the bytes themselves by hand.
set -eu
cd "$(dirname "$0")"
out=.regenerated
rm -rf "$out"
trap 'rm -rf "$out"' EXIT
oas3-gen generate client-mod -w -i openapi.json \
    -o "$out/hamlet_bazaar_client" --api-name BazaarApi \
    --only sign_in,sign_out,get_me,get_library,list_my_listings,list_listings,get_listing,create_listing,update_listing,publish_listing,unlist_listing,create_version,publish_version,purchase_listing,get_purchase,get_sell_config,download_package
cp "$out/hamlet_bazaar_client/src/client.rs" \
    "$out/hamlet_bazaar_client/src/types.rs" src/
# The generator's runtime crate turns on serde_json's preserve_order for
# the whole build, so src/support.rs stands in for what is used of it.
sed -i 's/oas3_gen_support::/crate::support::/g' \
    src/client.rs src/types.rs
