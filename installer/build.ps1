param(
    [Parameter(Mandatory=$true)][string]$Package,
    [Parameter(Mandatory=$true)][string]$Output
)
$ErrorActionPreference='Stop'
if (![IO.Path]::IsPathRooted($Package) -or ![IO.Path]::IsPathRooted($Output)) { throw 'Use absolute paths for -Package and -Output.' }
$zip=(Get-Item -LiteralPath $Package -ErrorAction Stop).FullName
$dest=[IO.Path]::GetFullPath($Output)
if ([IO.Path]::GetExtension($zip) -ine '.zip' -or [IO.Path]::GetExtension($dest) -ine '.exe') { throw 'Expected a ZIP input and EXE output.' }
$compiler=Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (!(Test-Path -LiteralPath $compiler -PathType Leaf)) { throw 'The Windows x64 .NET Framework compiler is missing.' }
Add-Type -AssemblyName System.IO.Compression
$prefix='Lens/'
$icon=Join-Path $PSScriptRoot ('.icon-'+[guid]::NewGuid().ToString('N')+'.ico')
$temp=Join-Path $PSScriptRoot ('.package-'+[guid]::NewGuid().ToString('N')+'.exe')
$shadow=$null
try {
    $file=[IO.File]::OpenRead($zip)
    try {
        $archive=[IO.Compression.ZipArchive]::new($file,[IO.Compression.ZipArchiveMode]::Read,$true,[Text.Encoding]::UTF8)
        try {
            # Windows tar.exe can emit legacy, unflagged GBK names.
            $firstName=($archive.Entries | Where-Object { $_.FullName -notin @('./','.\') } | Select-Object -First 1).FullName
            if (!$firstName) {throw 'Empty installer archive.'}
            if (($archive.Entries.FullName -match [char]0xfffd) -or !(($firstName.Replace('\','/') -replace '^(\./)+','').StartsWith($prefix,[StringComparison]::Ordinal))) {
                $archive.Dispose()
                $file.Position=0
                $archive=[IO.Compression.ZipArchive]::new($file,[IO.Compression.ZipArchiveMode]::Read,$true,[Text.Encoding]::GetEncoding(936))
            }
            $found=@{}
            foreach ($entry in $archive.Entries) {
                $relative=$entry.FullName.Replace('\','/') -replace '^(\./)+',''
                if ($relative -eq '') {continue}
                if (!$relative.StartsWith($prefix,[StringComparison]::Ordinal)) {throw "Unexpected root directory in archive: $relative"}
                $relative=$relative.Substring($prefix.Length)
                if ($relative -eq 'Lens.ico' -and $entry.Length -lt 1048576) {
                    $f=[IO.File]::Open($icon,[IO.FileMode]::CreateNew)
                    try {$s=$entry.Open();try {$s.CopyTo($f)} finally {$s.Dispose()}} finally {$f.Dispose()}
                }
                if ($relative -match '^Plugins/|\.plugin$|^Glass/Windhawk/windhawk-ui\.exe$|^Glass/Windhawk/(ModsRuntime/|AppData/Engine/Mods/32/|windhawk-mod[^/]*\.exe$)|^Glass/[^/]+\.wh\.cpp$') {throw 'Retired component in ZIP.'}
                $found[$relative]=$true
            }
            if (!$found['Lens.exe'] -or !(Test-Path -LiteralPath $icon -PathType Leaf)) {throw 'The ZIP is missing Lens.exe or a valid Lens.ico.'}
        } finally {$archive.Dispose()}
    } finally {$file.Dispose()}
    # CSC's /resource syntax treats commas as separators even in quoted paths.
    $packed=$zip
    if ($zip.Contains(',')) {
        $shadow=Join-Path $PSScriptRoot ('.copy-'+[guid]::NewGuid().ToString('N')+'.zip')
        Copy-Item -LiteralPath $zip -Destination $shadow
        $packed=$shadow
    }
    $argsList=@('/nologo','/target:winexe','/platform:x64','/optimize+','/codepage:65001',"/out:$temp",
        "/win32manifest:$PSScriptRoot\setup.manifest","/resource:$packed,Desktop.zip",
        '/r:System.Core.dll','/r:System.Drawing.dll','/r:System.Windows.Forms.dll',
        '/r:System.IO.Compression.dll','/r:Microsoft.CSharp.dll')
    if (Test-Path -LiteralPath $icon) { $argsList+="/win32icon:$icon" }
    & $compiler @argsList "$PSScriptRoot\Files.cs" "$PSScriptRoot\Setup.cs"
    if ($LASTEXITCODE -ne 0) { throw 'Setup compilation failed.' }
    [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest)) | Out-Null
    [IO.File]::Copy($temp,$dest,$true)
    Get-Item -LiteralPath $dest | Select-Object FullName,Length,LastWriteTime
} finally {
    foreach ($part in @($icon,$temp,$shadow)) {if ($part -and (Test-Path -LiteralPath $part -PathType Leaf)) {Remove-Item -LiteralPath $part -Force}}
}

