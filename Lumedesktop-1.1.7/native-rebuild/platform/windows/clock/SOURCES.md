# Native clock typography

Lens uses system fonts through DirectWrite. The split date, 24-hour scale,
and 12-hour strips are Lens layouts. The three older Lume profile keys
`welfare`, `mond` and `insideDream` are retained for compatibility with saved
settings. The corresponding Rainmeter layouts and fonts are no longer bundled.

The original native menus and editors are reused through the independent
`lume-widget-ui` library in `../widget_ui`. Their source attribution and GPL license
are retained in that directory rather than owned by the clock implementation.
