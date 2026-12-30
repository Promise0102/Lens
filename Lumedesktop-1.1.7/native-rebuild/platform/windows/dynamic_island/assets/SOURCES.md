# Lens island navigation assets

The original Lens mark uses two white shapes, shared between the rounded
black app tile and the transparent island navigation glyph. The master
is packaging/LumaDesk.svg. Run tools/render-lumadesk-identity.mjs with
sharp installed to rebuild the Windows ICO, title bar PNG and transparent
island assets. The historical asset filenames remain stable for builds.

`tool-clipboard.svg` and `tool-files.svg` are Lume's clipboard and file-staging
navigation drawings. Their PNGs are rendered at 128 × 128; inactive variants
retain the same artwork with reduced alpha. No external project assets are used.

Regenerate the tool PNGs with `tools/render-island-tool-icons.mjs` and an installed
`sharp` module (`LUME_SHARP_MODULE` may point to its module directory).
`island_assets.rc` embeds the five PNGs used by the native navigation.
