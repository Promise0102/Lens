param(
    [Parameter(Mandatory=$true)][string]$Package,
    [Parameter(Mandatory=$true)][string]$Output
)
$ErrorActionPreference='Stop'
if (![IO.Path]::IsPathRooted($Package) -or ![IO.Path]::IsPathRooted($Output)) { throw 'Use absolute paths for -Package and -Output.' }
$zip=(Get-Item -LiteralPath $Package -ErrorAction Stop).FullName
$dest=[IO.Path]::GetFullPath($Output)
if ([IO.Path]::GetExtension($zip) -ine '.zip' -or [IO.Path]::GetExtension($dest) -ine '.exe') { throw 'Expected a ZIP input and EXE output.' }
$repo=Split-Path -Parent $PSScriptRoot
$manifest=Join-Path $repo 'rust\Cargo.toml'
$triple='x86_64-pc-windows-msvc'
$target=if ($env:CARGO_TARGET_DIR) {[IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)} else { Join-Path $repo 'rust\target' }
foreach ($tool in 'rc.exe','link.exe','cargo.exe') {
    if (!(Get-Command $tool -ErrorAction SilentlyContinue)) {throw "Missing $tool. Use the x64 MSVC tools environment with Windows SDK and Rust 1.88 or later."}
}
Add-Type -AssemblyName System.IO.Compression
$stage=Join-Path ([IO.Path]::GetTempPath()) ('Lens-Package-'+[guid]::NewGuid().ToString('N'))
$icon=Join-Path $stage 'Lens.ico'
New-Item -ItemType Directory -Path $stage -ErrorAction Stop | Out-Null
try {
    # Copy first so validation and embedding operate on the same bytes.
    Copy-Item -LiteralPath $zip -Destination "$stage\Desktop.zip"
    $file=[IO.File]::OpenRead("$stage\Desktop.zip")
    try {
        $archive=[IO.Compression.ZipArchive]::new($file,[IO.Compression.ZipArchiveMode]::Read,$true,[Text.Encoding]::UTF8)
        try {
            if ($archive.Entries.FullName -match [char]0xfffd) {
                # Windows tar can use unflagged GBK names. Flagged names stay UTF-8.
                $archive.Dispose()
                $file.Position=0
                $archive=[IO.Compression.ZipArchive]::new($file,[IO.Compression.ZipArchiveMode]::Read,$true,[Text.Encoding]::GetEncoding(936))
            }
            $found=@{}
            foreach ($entry in $archive.Entries) {
                $name=$entry.FullName.Replace('\','/') -replace '^(\./)+',''
                if ($name -eq '' -or $name -ceq 'Lens/') {continue}
                if (!$name.StartsWith('Lens/',[StringComparison]::Ordinal)) {throw 'Unexpected root directory in ZIP.'}
                $relative=$name.Substring(5)
                if ($relative -match '(^|/)(\.\.?/|/)|(^|/)\.\.?$|[:*?"<>|]') {throw 'Unsafe path in ZIP.'}
                if ($relative.EndsWith('/')) {continue}
                if ($found.ContainsKey($relative)) {throw 'Duplicate file in ZIP.'}
                if ($relative -eq 'Lens.ico' -and $entry.Length -gt 0 -and $entry.Length -lt 1048576) {
                    $f=[IO.File]::Open($icon,[IO.FileMode]::CreateNew)
                    try {$s=$entry.Open();try {$s.CopyTo($f)} finally {$s.Dispose()}} finally {$f.Dispose()}
                }
                if ($relative -match '^Plugins/|\.plugin$|^Glass/Windhawk/windhawk-ui\.exe$|^Glass/Windhawk/(ModsRuntime/|AppData/Engine/Mods/32/|windhawk-mod[^/]*\.exe$)|^Glass/[^/]+\.wh\.cpp$') {throw 'Retired component in ZIP.'}
                $found[$relative]=$true
            }
            if (!$found['Lens.exe'] -or !(Test-Path -LiteralPath $icon -PathType Leaf)) {throw 'The ZIP is missing Lens.exe or a valid Lens.ico.'}
        } finally {$archive.Dispose()}
    } finally {$file.Dispose()}
    Copy-Item -LiteralPath "$PSScriptRoot\setup.manifest","$PSScriptRoot\setup.rc" -Destination $stage
    Push-Location $stage
    try {
        & rc.exe /nologo /c65001 /fo setup.res setup.rc
        if ($LASTEXITCODE -ne 0) {throw 'Setup resource compilation failed.'}
    } finally { Pop-Location }
    & cargo.exe rustc --manifest-path $manifest --locked --release --target $triple --target-dir $target -p lens-installer --bin lens-installer -- -C target-feature=+crt-static -C "link-arg=$stage\setup.res"
    if ($LASTEXITCODE -ne 0) { throw 'Setup compilation failed.' }
    $built=Join-Path $target "$triple\release\lens-installer.exe"
    [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest)) | Out-Null
    if ($built -ine $dest) {[IO.File]::Copy($built,$dest,$true)}
    Get-Item -LiteralPath $dest | Select-Object FullName,Length,LastWriteTime
} finally {
    foreach ($file in 'Lens.ico','Desktop.zip','setup.manifest','setup.rc','setup.res') {
        $path=Join-Path $stage $file
        if (Test-Path -LiteralPath $path -PathType Leaf) { Remove-Item -LiteralPath $path -Force }
    }
    [IO.Directory]::Delete($stage,$false)
}
