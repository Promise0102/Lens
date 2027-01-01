# Run the production SMTC policy tests without initializing real media sessions.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$manifest=(Resolve-Path -LiteralPath "$root\rust\Cargo.toml").Path
$flags=$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
try {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS='-C target-feature=+crt-static'
    & cargo test --manifest-path $manifest --release --target x86_64-pc-windows-msvc --locked --offline -p lens-widget-ui --lib winrt::media::
    if($LASTEXITCODE){throw 'SMTC policy tests failed'}
} finally {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS=$flags
}
