param(
    [Parameter(Mandatory)][string[]]$Package,
    [Parameter(Mandatory)][string]$OutputFile
)
$ErrorActionPreference='Stop'
$manifest=Join-Path $PSScriptRoot 'Cargo.toml'
$common=@('--manifest-path',$manifest,'--offline','--locked')
$desktop=@($Package | Where-Object {$_ -ne 'lumalink-android'})
$android=@('aarch64-linux-android','armv7-linux-androideabi','i686-linux-android','x86_64-linux-android')
$platforms=@()
$tree=@()
if($desktop.Count){
    $platforms+='x86_64-pc-windows-msvc'
    $selected=foreach($item in $desktop){'-p';$item}
    $tree+=& cargo tree @common @selected --target x86_64-pc-windows-msvc --edges normal,no-proc-macro --prefix none --format '{p}'
    if($LASTEXITCODE){throw 'Cannot resolve Windows production dependencies.'}
}
if($Package -contains 'lumalink-android'){
    $platforms+=$android
    $targets=foreach($abi in $android){'--target';$abi}
    $tree+=& cargo tree @common -p lumalink-android @targets --edges normal,no-proc-macro --prefix none --format '{p}'
    if($LASTEXITCODE){throw 'Cannot resolve Android production dependencies.'}
}
$filters=foreach($platform in $platforms){'--filter-platform';$platform}
$metadata=& cargo metadata @common @filters --format-version 1
if($LASTEXITCODE){throw 'Cannot locate dependency source packages.'}
$wanted=@{}
foreach($row in $tree){
    if($row -match '^(\S+) v(\S+)'){$wanted[$Matches[1]+' '+$Matches[2]]=$true}
}
$packages=($metadata|ConvertFrom-Json).packages|Sort-Object name,version
$text=[Text.StringBuilder]::new()
[void]$text.AppendLine('Lens - third-party Rust dependencies for '+($Package -join ', '))
foreach($pkg in $packages){
    $key=$pkg.name+' '+$pkg.version
    if(!$wanted.ContainsKey($key)){continue}
    $wanted.Remove($key)
    if(!$pkg.source){continue}
    $dir=Split-Path -Parent $pkg.manifest_path
    $files=Get-ChildItem -LiteralPath $dir -File | Where-Object {$_.Name -match '^(LICENSE|COPYING|COPYRIGHT|NOTICE)'} | Sort-Object Name
    # Both crates omit the repository-level MIT text. Pinned source:
    # https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE
    if(!$files -and $key -in 'webview2-com 0.39.1','webview2-com-sys 0.39.1'){
        $files=Get-Item -LiteralPath "$PSScriptRoot\WebView2-RS-LICENSE.txt"
    }
    if(!$files){throw "Missing license text for $key"}
    [void]$text.AppendLine().AppendLine('=== '+$key+' ===').AppendLine($pkg.license)
    foreach($file in $files){
        [void]$text.AppendLine($file.Name).AppendLine([IO.File]::ReadAllText($file.FullName))
    }
}
if(!$tree -or $wanted.Count){throw 'Rust license collection incomplete.'}
[IO.File]::WriteAllText($OutputFile,$text.ToString(),[Text.UTF8Encoding]::new($false))
