# Standalone model fixtures use the same static MSVC runtime as the host.
$ErrorActionPreference='Stop'
$manifest=(Resolve-Path -LiteralPath "$PSScriptRoot\..\rust\Cargo.toml").Path
$flags=$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
$target='x86_64-pc-windows-msvc'
try {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS='-C target-feature=+crt-static'
    & cargo build --release --target $target --locked --offline --manifest-path $manifest -p lens-core
    if ($LASTEXITCODE) {throw 'Rust model build failed.'}
    $info=& cargo metadata --manifest-path $manifest --locked --offline --no-deps --format-version 1
    if ($LASTEXITCODE) {throw 'Rust workspace metadata failed.'}
    Join-Path ($info | ConvertFrom-Json).target_directory "$target\release\lens_core.lib"
    'kernel32.lib','ntdll.lib','userenv.lib','ws2_32.lib','dbghelp.lib','dwmapi.lib','synchronization.lib','user32.lib'
} finally { $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS=$flags }
